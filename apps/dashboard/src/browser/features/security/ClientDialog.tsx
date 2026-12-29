import { ConfirmDialog, DetailFacts, FormField, Select } from "@homelab/ui";
import { useState } from "react";

import { ReasonField } from "./ReasonField";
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
    ],
    drop: [
        "Drop this kept block?",
        "Discard this saved block before blocking resumes.",
        "Drop block",
    ],
    exempt: [
        "Exempt this address?",
        "This IP will bypass local and list-based blocks. Sign-in requirements still apply.",
        "Exempt address",
    ],
    unexempt: [
        "Remove this exemption?",
        "This IP can be blocked again by local detections or an active list.",
        "Remove exemption",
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
    const [reason, setReason] = useState("");
    const [action] = useState(row.action);
    const [exemption, setExemption] = useState<Exemption>(
        action === "exempt" ? "1440" : "0"
    );
    const change = useSecurityChange();
    const lift = action !== "unexempt";
    if (!action) return null;
    const client = row.client ?? "";
    const [title, description, confirmLabel] = texts[action];
    return (
        <ConfirmDialog
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            variant="primary"
            confirmDisabled={
                disabled || action !== row.action || !client || reason.trim().length === 0
            }
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    change.mutateAsync({
                        requestId: request.requestId,
                        change: lift
                            ? {
                                  action: "unblock",
                                  reason: reason.trim(),
                                  client,
                                  ...(exemption === "lasting"
                                      ? { exemptLasting: true }
                                      : { exemptMinutes: Number(exemption) }),
                              }
                            : { action: "unexempt", reason: reason.trim(), client },
                    })
                );
                onClose();
            }}
        >
            <DetailFacts layout="row" items={[{ label: "Address", value: client }]} />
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
            <ReasonField value={reason} onChange={setReason} />
        </ConfirmDialog>
    );
}
