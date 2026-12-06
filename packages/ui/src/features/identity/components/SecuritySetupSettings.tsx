import { authLogout } from "@homelab/contracts/generated/httpValidators";
import { ArrowRight, LogOut, RotateCw, ShieldCheck } from "lucide-react";
import { useState } from "react";

import { Button, Card, ErrorNotice, LoadingState, PageHeader } from "../../../index";
import type { IdentityClient } from "../api/IdentityClient";
import { useAccountSettings } from "../hooks/useAccountSettings";
import { AccountActionDialog } from "./dialogs/AccountActionDialog";
import { RecoveryCodesDialog } from "./dialogs/RecoveryCodesDialog";
import { AuthenticatorAppsPanel } from "./panels/AuthenticatorAppsPanel";
import { SecurityKeysPanel } from "./panels/SecurityKeysPanel";

/**
 * Show only the security methods of account settings to an account that has none, so
 * it registers its first one. Registering ends the sign-in the application had, so the
 * view keeps its own state until the recovery codes, which are shown once, are saved.
 * @returns The security method panels, their dialogs and the new recovery codes.
 */
export function SecuritySetupSettings({
    client,
    onComplete,
    onSignedOut,
}: {
    readonly client: IdentityClient;
    /** The method is registered and the recovery codes are saved. */
    readonly onComplete: () => void;
    readonly onSignedOut: () => void;
}) {
    const state = useAccountSettings(client),
        { account } = state;
    const [enrolled, setEnrolled] = useState(false);
    const [busy, setBusy] = useState(false);
    const [failure, setFailure] = useState<unknown>();
    let content;
    if (enrolled)
        content = (
            <Card className="space-y-4">
                <p className="text-sm leading-6 text-primary-300">
                    Continue to open the dashboard with your verified sign-in.
                </p>
                <Button icon={ArrowRight} onClick={onComplete}>
                    Continue
                </Button>
            </Card>
        );
    else if (account.isPending)
        content = <LoadingState label="Loading security methods…" />;
    else if (account.data)
        content = (
            <div className="grid gap-4 xl:grid-cols-2">
                <SecurityKeysPanel data={account.data} onAction={state.setAction} />
                <AuthenticatorAppsPanel data={account.data} onAction={state.setAction} />
            </div>
        );
    else
        content = (
            <Card className="space-y-4">
                <ErrorNotice error={account.error} />
                <Button
                    icon={RotateCw}
                    busy={account.isFetching}
                    onClick={() => void account.refetch()}
                >
                    Try again
                </Button>
            </Card>
        );
    return (
        <div className="w-full space-y-4">
            <PageHeader
                icon={ShieldCheck}
                title="Set up two-step verification"
                description={
                    enrolled
                        ? "Your security method is registered."
                        : "Your account needs a security key or an authenticator app before you can use the dashboard. Add one to continue."
                }
                actions={
                    !enrolled && (
                        <Button
                            icon={LogOut}
                            variant="secondary"
                            busy={busy}
                            onClick={() => {
                                client.cancelActions();
                                setBusy(true);
                                setFailure(undefined);
                                void client
                                    .request(authLogout, {})
                                    .then(onSignedOut)
                                    .catch(setFailure)
                                    .finally(() => setBusy(false));
                            }}
                        >
                            Sign out
                        </Button>
                    )
                }
            />
            {failure !== undefined && <ErrorNotice error={failure} />}
            {content}
            {state.action !== undefined && account.data && (
                <AccountActionDialog
                    action={state.action}
                    client={client}
                    email={account.data.user.email}
                    emailVerified={account.data.user.emailVerified}
                    onClose={state.closeAction}
                    onComplete={async (message) => {
                        setEnrolled(true);
                        await state.refresh(message);
                    }}
                    onRecoveryCodes={state.setRecovery}
                />
            )}
            {state.recovery && (
                <RecoveryCodesDialog
                    codes={state.recovery}
                    // The codes are shown once. Setup finishes only when the operator
                    // says they are saved.
                    confirmOnly
                    onClose={() => {
                        state.setRecovery(undefined);
                        onComplete();
                    }}
                />
            )}
        </div>
    );
}
