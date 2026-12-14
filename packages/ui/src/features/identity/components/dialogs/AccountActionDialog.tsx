import type { AccountSnapshot } from "../../api/schemas";
import type { AccountAction, AccountDialogProps } from "../../types";
import { AuthenticatorDialog } from "./AuthenticatorDialog";
import { EmailDialog } from "./EmailDialog";
import { PasswordDialog } from "./PasswordDialog";
import { SecurityChangeDialog } from "./SecurityChangeDialog";
import { SecurityKeyDialog } from "./SecurityKeyDialog";

/**
 * Select the account dialog for the requested security or profile action.
 * @returns The component's rendered content for its current state.
 */
export function AccountActionDialog({
    action,
    account,
    onRecoveryCodes,
    ...props
}: AccountDialogProps & {
    readonly action: AccountAction;
    readonly account: AccountSnapshot;
    readonly onRecoveryCodes: (codes: readonly string[]) => void;
}) {
    switch (action) {
        case "password": {
            return <PasswordDialog {...props} />;
        }
        case "email": {
            return (
                <EmailDialog
                    {...props}
                    email={account.user.email}
                    emailVerified={account.user.emailVerified}
                />
            );
        }
        case "webauthn": {
            return <SecurityKeyDialog {...props} onRecoveryCodes={onRecoveryCodes} />;
        }
        case "totp": {
            return <AuthenticatorDialog {...props} onRecoveryCodes={onRecoveryCodes} />;
        }
        default: {
            return (
                <SecurityChangeDialog
                    {...props}
                    action={action}
                    account={account}
                    onRecoveryCodes={onRecoveryCodes}
                />
            );
        }
    }
}
