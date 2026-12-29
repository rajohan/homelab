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
    disabled,
    kept,
    onClose,
}: {
    readonly disabled: boolean;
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
    const [reviewed] = useState({
        installation: status.installation,
        revision: status.revision,
        stop: status.emergencyStopAt,
    });
    const [reason, setReason] = useState("");
    const [acknowledged, setAcknowledged] = useState(false);
    const change = useSecurityChange();
    const changed =
        reviewed.installation !== status.installation ||
        reviewed.revision !== status.revision ||
        reviewed.stop !== status.emergencyStopAt ||
        hosts.some((host) => !status.eligibleHosts.includes(host)) ||
        lists.some((key) => !sources.some((source) => source.key === key));
    const valid =
        !disabled &&
        !changed &&
        hosts.length > 0 &&
        reason.trim().length > 0 &&
        (!status.emergencyStop || acknowledged);
    return (
        <ConfirmDialog
            title="Start a blocking trial?"
            description="Blocking starts immediately, including any lists you select. Confirm within five minutes to keep it on."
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
                                ? { emergencyAcknowledged: reviewed.stop ?? "" }
                                : {}),
                        },
                    })
                );
                onClose();
            }}
        >
            <Fieldset legend="Public apps">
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
                        <span className="min-w-0 wrap-anywhere">{name}</span>
                    </Checkbox>
                ))}
            </Fieldset>
            {sources.length > 0 && (
                <Fieldset
                    legend="External lists"
                    description="Listed IPs stay blocked until removed or expired."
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
                            <span className="min-w-0 wrap-anywhere">
                                {row.name}
                                {row.eligible !== null && (
                                    <span className="block text-xs text-primary-400">
                                        {row.eligible.toLocaleString("en")} eligible{" "}
                                        {row.eligible === 1 ? "address" : "addresses"}
                                    </span>
                                )}
                            </span>
                        </Checkbox>
                    ))}
                </Fieldset>
            )}
            <FormField label="Local block duration">
                <Select
                    value={minutes}
                    onChange={setMinutes}
                    options={durations.map((value) => ({
                        value,
                        label: value + " minutes",
                    }))}
                />
            </FormField>
            {status.emergencyStop && (
                <Checkbox
                    label="Turn blocking on again after the emergency stop"
                    checked={acknowledged}
                    onChange={setAcknowledged}
                >
                    Override the emergency stop.
                </Checkbox>
            )}
            <ReasonField value={reason} onChange={setReason} />
            {changed && (
                <Notice tone="warning">
                    The scope changed. Close and review it again.
                </Notice>
            )}
        </ConfirmDialog>
    );
}
