import type { SecurityRequest } from "@homelab/contracts/security";
import { ConfirmDialog } from "@homelab/ui";
import type { ReactNode } from "react";

import { useRequest } from "./useRequest";
import { useSecurityChange } from "./useSecurityChange";

/** Confirm a single Edge action and record the choice shown to the operator.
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
    const send = useSecurityChange();
    return (
        <ConfirmDialog
            title={title}
            description={description}
            confirmLabel={confirmLabel}
            variant="primary"
            confirmDisabled={disabled}
            onClose={onClose}
            onConfirm={async () => {
                await request.run(() =>
                    send.mutateAsync({
                        requestId: request.requestId,
                        change: { ...change, reason: title.replace(/\?$/u, "") },
                    })
                );
                onClose();
            }}
        >
            {children}
        </ConfirmDialog>
    );
}
