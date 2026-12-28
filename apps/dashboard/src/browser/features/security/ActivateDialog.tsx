import type { SecurityStatus } from "@homelab/contracts/security";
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

/** Confirm the scope and duration of blocking before Edge starts its five-minute trial.
 * @param props - The reviewed status and the action that closes the dialog.
 * @returns A confirmation that names every selected public name and the time one address stays blocked.
 */
export function ActivateDialog({
    status,
    onClose,
}: {
    readonly status: SecurityStatus;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [hosts, setHosts] = useState<readonly string[]>([]);
    const [minutes, setMinutes] = useState<(typeof durations)[number]>("15");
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
                            banMinutes: Number(minutes),
                            ...(status.emergencyStop
                                ? { emergencyAcknowledged: true }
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
            <FormField
                label="Block one address for"
                description="Each block expires by itself. No range and no permanent block exists."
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
            <Notice tone="neutral">
                Edge first checks that Auth and the dashboard still answer. Activation can
                take up to a minute and a half.
            </Notice>
        </ConfirmDialog>
    );
}
