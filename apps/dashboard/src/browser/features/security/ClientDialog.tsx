import {
    ConfirmDialog,
    DetailFacts,
    FormField,
    Notice,
    Select,
    Timestamp,
} from "@homelab/ui";
import { useState } from "react";

import { useExpired } from "../operations/useExpired";
import type { SecurityRow } from "./securityRows";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

const exemptions = [
    ["0", "No exemption"],
    ["60", "1 hour"],
    ["360", "6 hours"],
    ["1440", "24 hours"],
    ["lasting", "Until removed"],
] as const;
type Exemption = (typeof exemptions)[number][0];

const texts = {
    unblock: [
        "Lift this block?",
        "New detections or list entries can block this IP again unless you grant an exemption.",
        "Lift block",
        "Block rule",
    ],
    drop: [
        "Drop this kept block?",
        "Discard this saved block before blocking resumes.",
        "Drop block",
        "Block rule",
    ],
    exempt: [
        "Exempt this address?",
        "This IP will bypass local and list-based blocks. Sign-in requirements still apply.",
        "Exempt address",
        "Last list",
    ],
    unexempt: [
        "Remove this exemption?",
        "This IP can be blocked again by local detections or an active list.",
        "Remove exemption",
        "Granted by",
    ],
} as const;

/** Lift the block on one address, drop the block Edge keeps for it, exempt it from a list, or remove its exemption, with the exact record in view.
 * @param props - The selected row with its address and action, and the action that closes the dialog.
 * @returns A confirmation that succeeds only when Edge measured the effect in Traefik.
 */
export function ClientDialog({
    row,
    disabled,
    onClose,
}: {
    readonly disabled: boolean;
    readonly row: SecurityRow;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [target] = useState(row.target);
    const expired = useExpired(Date.parse(target?.until ?? ""));
    const [exemption, setExemption] = useState<Exemption>(
        target?.action === "exempt" ? "1440" : "0"
    );
    const change = useSecurityChange();
    if (!target) return null;
    const { action, client, source, since, until } = target;
    const changed =
        action !== row.target?.action ||
        client !== row.target.client ||
        source !== row.target.source ||
        since !== row.target.since ||
        until !== row.target.until ||
        (Boolean(until) && expired);
    const lift = action !== "unexempt";
    const [title, description, confirmLabel, sourceLabel] = texts[action];
    const duration = exemptions.find(([value]) => value === exemption)?.[1];
    return (
        <ConfirmDialog
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            variant="primary"
            confirmDisabled={disabled || changed || !client}
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: lift
                            ? {
                                  action: "unblock",
                                  reason:
                                      !duration || exemption === "0"
                                          ? confirmLabel
                                          : "Exemption: " + duration,
                                  client,
                                  ...(exemption === "lasting"
                                      ? { exemptLasting: true }
                                      : { exemptMinutes: Number(exemption) }),
                              }
                            : { action: "unexempt", reason: confirmLabel, client },
                    })
                );
                onClose();
            }}
        >
            {changed && (
                <Notice tone="warning">
                    Record changed or expired. Review it again.
                </Notice>
            )}
            <DetailFacts
                layout="list"
                items={[
                    { label: "Address", value: client },
                    { label: sourceLabel, value: source },
                    ...(until
                        ? [{ label: "Expires", value: <Timestamp value={until} /> }]
                        : []),
                ]}
            />
            {lift && (
                <FormField label="Exemption">
                    <Select
                        value={exemption}
                        onChange={setExemption}
                        options={exemptions
                            .filter(([value]) => action !== "exempt" || value !== "0")
                            .map(([value, label]) => ({ value, label }))}
                    />
                </FormField>
            )}
        </ConfirmDialog>
    );
}
