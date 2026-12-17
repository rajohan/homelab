import {
    authRemoveFactor,
    authRevokeAll,
    authRevokeApplication,
    authRevokeOthers,
    authRevokeSession,
    authRotateRecovery,
} from "@homelab/contracts/generated/httpValidators";

import { Timestamp } from "../../../../components/Inventory/Timestamp";
import { ConfirmDialog, Notice } from "../../../../index";
import type { AccountSnapshot } from "../../api/schemas";
import type { AccountDialogProps, ConfirmationAction } from "../../types";
import { confirmationCopy } from "../../validation/confirmationCopy";
import { confirmationMessage } from "../../validation/confirmationMessage";
import { sessionClient } from "../panels/sessionClient";

/**
 * Confirm factor removal, recovery-code rotation or session revocation.
 * @returns The component's rendered content for its current state.
 */
export function SecurityChangeDialog({
    client,
    onClose,
    onComplete,
    action,
    account,
    onRecoveryCodes,
}: AccountDialogProps & {
    readonly account: AccountSnapshot;
    readonly action: ConfirmationAction;
    readonly onRecoveryCodes: (codes: readonly string[]) => void;
}) {
    const target = typeof action === "object" ? action : undefined;
    const session =
        target?.kind === "session"
            ? account.sessions.find(
                  (item) => item.id === target.id && item.current === target.current
              )
            : undefined;
    const unavailable =
        (target?.kind === "session" && !session) ||
        (target?.kind === "remove" &&
            (account.factors.length < 2 ||
                !account.factors.some((factor) => factor.id === target.id))) ||
        (target?.kind === "application" &&
            !account.applications.some((app) => app.id === target.id)) ||
        (action === "others" && !account.sessions.some((item) => !item.current)) ||
        (action === "recovery" && account.factors.length === 0);
    return (
        <ConfirmDialog
            confirmDisabled={unavailable}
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
        >
            {unavailable && (
                <Notice tone="warning">
                    Account settings changed. Close this dialog and review the available
                    actions.
                </Notice>
            )}
            {session && (
                <div className="space-y-1 rounded-lg border border-primary-700 bg-surface-card p-3 text-sm wrap-anywhere">
                    <p className="font-medium">{sessionClient(session.userAgent).name}</p>
                    <p>
                        Last active <Timestamp value={session.lastSeenAt} />
                    </p>
                    <p>
                        Started <Timestamp value={session.createdAt} />
                    </p>
                    <p className="text-xs text-primary-300">{session.userAgent}</p>
                </div>
            )}
        </ConfirmDialog>
    );
}
