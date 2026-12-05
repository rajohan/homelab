import {
    authRemoveFactor,
    authRevokeAll,
    authRevokeApplication,
    authRevokeOthers,
    authRevokeSession,
    authRotateRecovery,
} from "@homelab/contracts/generated/httpValidators";

import { ConfirmDialog } from "../../../../index";
import type { AccountDialogProps, ConfirmationAction } from "../../types";
import { confirmationCopy } from "../../validation/confirmationCopy";
import { confirmationMessage } from "../../validation/confirmationMessage";

/**
 * Confirm factor removal, recovery-code rotation or session revocation.
 * @returns The component's rendered content for its current state.
 */
export function SecurityChangeDialog({
    client,
    onClose,
    onComplete,
    action,
    onRecoveryCodes,
}: AccountDialogProps & {
    readonly action: ConfirmationAction;
    readonly onRecoveryCodes: (codes: readonly string[]) => void;
}) {
    return (
        <ConfirmDialog
            {...confirmationCopy(action)}
            onClose={onClose}
            onConfirm={async () => {
                if (typeof action === "object") {
                    await client.action(
                        {
                            remove: authRemoveFactor,
                            application: authRevokeApplication,
                            session: authRevokeSession,
                        }[action.kind],
                        { id: action.id }
                    );
                } else if (action === "recovery") {
                    const result = await client.action(authRotateRecovery, {});
                    onRecoveryCodes(result.recoveryCodes);
                } else if (action === "all") {
                    await client.action(authRevokeAll, {});
                } else {
                    await client.action(authRevokeOthers, {});
                }
                await onComplete(confirmationMessage(action));
            }}
        />
    );
}
