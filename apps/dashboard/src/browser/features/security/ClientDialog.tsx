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
] as const;

/** Lift the block on one address, or remove its exemption, with the exact record in view.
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
    const [minutes, setMinutes] = useState<(typeof exemptions)[number][0]>("0");
    const change = useSecurityChange();
    const lift = row.action === "unblock";
    const client = row.client ?? "";
    return (
        <ConfirmDialog
            title={lift ? "Lift this block?" : "Remove this exemption?"}
            description={
                lift
                    ? "Edge rewrites the block route without this address and asks Traefik which route it uses. Success is reported only when Traefik confirmed it."
                    : "New detections of this address can block it again while Block is on."
            }
            confirmLabel={lift ? "Lift block" : "Remove exemption"}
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
                                  exemptMinutes: Number(minutes),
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
                    label="Exemption afterwards"
                    description="An exempt address is still detected but not blocked. An exemption opens nothing that sign-in or source limits protect."
                >
                    <Select
                        value={minutes}
                        onChange={setMinutes}
                        options={exemptions.map(([value, label]) => ({ value, label }))}
                    />
                </FormField>
            )}
            <ReasonField value={reason} onChange={setReason} />
        </ConfirmDialog>
    );
}
