import type { SecurityOverview, SecurityStatus } from "@homelab/contracts/security";
import {
    Checkbox,
    ConfirmDialog,
    Fieldset,
    FormField,
    Notice,
    Select,
} from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

const durations = ["5", "15", "30", "60"] as const;
type Minutes = (typeof durations)[number];

/** Confirm the scope and duration of blocking before Edge starts its five-minute trial.
 * @param props - The reviewed status, the terms last confirmed if the dashboard kept any, and the action that closes the dialog.
 * @returns A confirmation that names every selected public name, every selected list and the time one address stays blocked.
 */
export function ActivateDialog({
    status,
    kept,
    onClose,
}: {
    readonly status: SecurityStatus;
    readonly kept?: NonNullable<SecurityOverview["kept"]> | undefined;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const sources = status.central.sources;
    // The terms last confirmed fill in the choices. Nothing starts without a trial.
    const [hosts, setHosts] = useState<readonly string[]>(
        () => kept?.hosts.filter((name) => status.eligibleHosts.includes(name)) ?? []
    );
    const [lists, setLists] = useState<readonly string[]>(
        () => kept?.lists.filter((key) => sources.some((row) => row.key === key)) ?? []
    );
    const [minutes, setMinutes] = useState<Minutes>(
        () => durations.find((value) => Number(value) === kept?.banMinutes) ?? "15"
    );
    const remembered = Boolean(kept && kept.hosts.length > 0);
    const [reason, setReason] = useState("");
    const [acknowledged, setAcknowledged] = useState(false);
    const change = useSecurityChange();
    const valid =
        hosts.length > 0 &&
        reason.trim().length > 0 &&
        (!status.emergencyStop || acknowledged);
    return (
        <ConfirmDialog
            title="Start a blocking trial?"
            description="Edge blocks for five minutes on trial and returns to Observe by itself unless you confirm. Only new detections block. Nothing detected before now is applied."
            confirmLabel="Start trial"
            variant="danger"
            confirmDisabled={!valid}
            onClose={onClose}
            onConfirm={async () => {
                const [first, ...others] = hosts;
                if (first === undefined) return;
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: {
                            action: "activate",
                            reason: reason.trim(),
                            revision: status.revision,
                            hosts: [first, ...others],
                            ...(lists.length > 0 ? { lists: [...lists] } : {}),
                            banMinutes: Number(minutes),
                            ...(status.emergencyStop
                                ? { emergencyAcknowledged: status.emergencyStopAt ?? "" }
                                : {}),
                        },
                    })
                );
                onClose();
            }}
        >
            <Fieldset
                legend="Public names to block on"
                description="Administration paths, Auth, the dashboard, SSH, DNS and internal traffic are never blocked."
            >
                {status.eligibleHosts.map((name) => (
                    <Checkbox
                        key={name}
                        label={name}
                        checked={hosts.includes(name)}
                        onChange={(checked) =>
                            setHosts(
                                checked
                                    ? [...hosts, name]
                                    : hosts.filter((host) => host !== name)
                            )
                        }
                    >
                        {name}
                    </Checkbox>
                ))}
            </Fieldset>
            {sources.length > 0 && (
                <Fieldset
                    legend="External lists to refuse"
                    description="An address on a selected list is refused on the selected names for as long as the list names it. Ranges on a list are never refused. Without a selection, lists are only counted."
                >
                    {sources.map((row) => (
                        <Checkbox
                            key={row.key}
                            label={row.name}
                            checked={lists.includes(row.key)}
                            onChange={(checked) =>
                                setLists(
                                    checked
                                        ? [...lists, row.key]
                                        : lists.filter((key) => key !== row.key)
                                )
                            }
                        >
                            {row.name} · {row.eligible ?? row.addresses} addresses
                        </Checkbox>
                    ))}
                </Fieldset>
            )}
            <FormField
                label="Block one address for"
                description="Each block from a detection expires by itself. No range and no permanent block exists."
            >
                <Select
                    value={minutes}
                    onChange={setMinutes}
                    options={durations.map((value) => ({
                        value,
                        label: value + " minutes",
                    }))}
                />
            </FormField>
            <ReasonField value={reason} onChange={setReason} />
            {status.emergencyStop && (
                <Checkbox
                    label="Turn blocking on again after the emergency stop"
                    checked={acknowledged}
                    onChange={setAcknowledged}
                >
                    The emergency stop was used on Edge. Turn blocking on again.
                </Checkbox>
            )}
            {remembered && (
                <Notice tone="neutral">
                    Filled in from the terms last confirmed. Change them as needed.
                </Notice>
            )}
            <Notice tone="neutral">
                Edge first checks that Auth and the dashboard still answer. Activation can
                take up to a minute and a half.
            </Notice>
        </ConfirmDialog>
    );
}
