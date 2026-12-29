import { ConfirmDialog, DetailFacts, FormField, Select, Timestamp } from "@homelab/ui";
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
    ["lasting", "Until an operator removes it"],
] as const;
type Exemption = (typeof exemptions)[number][0];

const texts = {
    unblock: [
        "Lift this block?",
        "Edge rewrites the block route without this address and asks Traefik which route it uses. Success is reported only when Traefik confirmed it.",
        "Lift block",
    ],
    drop: [
        "Drop this kept block?",
        "Edge is in Observe and keeps this block to bring it back with blocking. Edge drops it, so it does not come back, and asks Traefik whether anything is still refused. Success is reported only when Traefik confirmed it.",
        "Drop block",
    ],
    exempt: [
        "Exempt this address?",
        "A list names an address again at every reading, so only an exemption keeps it from being refused. Edge rewrites the route without this address and asks Traefik which route it uses.",
        "Exempt address",
    ],
    unexempt: [
        "Remove this exemption?",
        "New detections of this address, and a list that names it, can block it again while Block is on.",
        "Remove exemption",
    ],
} as const;

/** Lift the block on one address, drop the block Edge keeps for it, exempt it from a list, or remove its exemption, with the exact record in view.
 * @param props - The selected row with its address and action, and the action that closes the dialog.
 * @returns A confirmation that succeeds only when Edge measured the effect in Traefik.
 */
export function ClientDialog({
    row,
    onClose,
}: {
    readonly row: SecurityRow;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const action = row.action ?? "unblock";
    const [exemption, setExemption] = useState<Exemption>(
        action === "exempt" ? "1440" : "0"
    );
    const change = useSecurityChange();
    const lift = action !== "unexempt";
    const client = row.client ?? "";
    const [title, description, confirmLabel] = texts[action];
    return (
        <ConfirmDialog
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            variant="primary"
            confirmDisabled={!client || reason.trim().length === 0}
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
            <DetailFacts
                layout="row"
                items={row.facts.map((fact) => ({
                    label: fact.label,
                    value: fact.time ? <Timestamp value={fact.value} /> : fact.value,
                    ...(fact.detail ? { detail: fact.detail } : {}),
                }))}
            />
            {lift && (
                <FormField
                    label={action === "exempt" ? "Exempt for" : "Exemption afterwards"}
                    description="An exempt address is still detected but not blocked, by a detection or by a list. An exemption opens nothing that sign-in or source limits protect."
                >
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
