import type { SecurityRequest } from "@homelab/contracts/security";
import { ConfirmDialog } from "@homelab/ui";
import { type ReactNode, useState } from "react";

import { ReasonField } from "./ReasonField";
import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

/** Confirm one change on Edge that needs nothing from the operator but a reason.
 * @param props - What the dialog says, the change it sends, optional detail, and the action that closes it.
 * @returns A confirmation that stays open until Edge has answered the change.
 */
export function ChangeDialog({
    disabled,
    title,
    description,
    confirmLabel,
    change,
    children,
    onClose,
}: {
    readonly disabled: boolean;
    readonly title: string;
    readonly description: string;
    readonly confirmLabel: string;
    readonly change: Omit<SecurityRequest, "reason">;
    readonly children?: ReactNode;
    readonly onClose: () => void;
}) {
    const request = useRequest();
    const [reason, setReason] = useState("");
    const send = useSecurityChange();
    return (
        <ConfirmDialog
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            variant="primary"
            confirmDisabled={disabled || reason.trim().length === 0}
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    send.mutateAsync({
                        requestId: request.requestId,
                        change: { ...change, reason: reason.trim() },
                    })
                );
                onClose();
            }}
        >
            {children}
            <ReasonField value={reason} onChange={setReason} />
        </ConfirmDialog>
    );
}
