import { RotateCw, Settings } from "lucide-react";
import type { ReactNode } from "react";

import {
    Button,
    Card,
    ErrorNotice,
    LoadingState,
    PageHeader,
    PageSections,
} from "../../../index";
import type { IdentityClient } from "../api/IdentityClient";
import { IdentityError } from "../api/IdentityError";
import { useAccountSettings } from "../hooks/useAccountSettings";
import { AccountActionDialog } from "./dialogs/AccountActionDialog";
import { RecoveryCodesDialog } from "./dialogs/RecoveryCodesDialog";
import { AccountIdentityPanel } from "./panels/AccountIdentityPanel";
import { ActivityPanel } from "./panels/ActivityPanel";
import { ApprovedApplicationsPanel } from "./panels/ApprovedApplicationsPanel";
import { AuthenticatorAppsPanel } from "./panels/AuthenticatorAppsPanel";
import { DisableMfaPanel } from "./panels/DisableMfaPanel";
import { PasswordPanel } from "./panels/PasswordPanel";
import { ProfilePanel } from "./panels/ProfilePanel";
import { RecoveryCodesPanel } from "./panels/RecoveryCodesPanel";
import { SecurityKeysPanel } from "./panels/SecurityKeysPanel";
import { SessionsPanel } from "./panels/SessionsPanel";
/**
 * Load account security settings and coordinate dialogs, notices and session changes.
 * @returns The component's rendered content for its current state.
 */
export function AccountSettings({
    client,
    signInPath = "/login",
    children,
}: {
    client: IdentityClient;
    signInPath?: string;
    children?: ReactNode;
}) {
    const state = useAccountSettings(client),
        { account } = state;
    if (account.isPending) return <LoadingState label="Loading account settings…" />;
    if (
        !account.data ||
        (account.error instanceof IdentityError && account.error.status === 401)
    )
        return (
            <Card className="space-y-4">
                <h1 className="text-2xl font-semibold">Account settings</h1>
                <ErrorNotice error={account.error} />
                {account.error instanceof IdentityError &&
                account.error.status === 401 ? (
                    <a href={signInPath} className="text-accent-300 underline">
                        Sign in to continue
                    </a>
                ) : (
                    <Button
                        icon={RotateCw}
                        busy={account.isFetching}
                        onClick={() => void account.refetch()}
                    >
                        Try again
                    </Button>
                )}
            </Card>
        );
    return (
        <div className="w-full space-y-4">
            {account.isError && <ErrorNotice error={account.error} />}
            <PageHeader
                icon={Settings}
                title="Account settings"
                description="Manage your sign-in details, two-factor authentication and active sessions."
            />
            <PageSections
                label="Settings sections"
                sections={[
                    {
                        id: "profile",
                        label: "Account",

                        content: (
                            <div className="grid min-w-0 gap-4">
                                <AccountIdentityPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                />
                                <ProfilePanel
                                    data={account.data}
                                    onAction={state.setAction}
                                    notice={
                                        state.notice?.section === "profile"
                                            ? state.notice.message
                                            : undefined
                                    }
                                />
                            </div>
                        ),
                    },
                    {
                        id: "sign-in",
                        label: "Sign-in & recovery",

                        content: (
                            <div className="grid min-w-0 gap-4">
                                <PasswordPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                    notice={
                                        state.notice?.section === "password"
                                            ? state.notice.message
                                            : undefined
                                    }
                                />
                                <div className="grid gap-4 xl:grid-cols-2">
                                    <SecurityKeysPanel
                                        data={account.data}
                                        onAction={state.setAction}
                                        notice={
                                            state.notice?.section === "keys"
                                                ? state.notice.message
                                                : undefined
                                        }
                                    />
                                    <AuthenticatorAppsPanel
                                        data={account.data}
                                        onAction={state.setAction}
                                        notice={
                                            state.notice?.section === "authenticators"
                                                ? state.notice.message
                                                : undefined
                                        }
                                    />
                                </div>
                                <RecoveryCodesPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                    notice={
                                        state.notice?.section === "recovery"
                                            ? state.notice.message
                                            : undefined
                                    }
                                />
                                <DisableMfaPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                />
                            </div>
                        ),
                    },
                    {
                        id: "access",
                        label: "Sessions & access",

                        content: (
                            <div className="grid min-w-0 gap-4">
                                <SessionsPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                    notice={
                                        state.notice?.section === "sessions"
                                            ? state.notice.message
                                            : undefined
                                    }
                                />
                                <ApprovedApplicationsPanel
                                    data={account.data}
                                    onAction={state.setAction}
                                    notice={
                                        state.notice?.section === "applications"
                                            ? state.notice.message
                                            : undefined
                                    }
                                />
                            </div>
                        ),
                    },
                    ...(children
                        ? [
                              {
                                  id: "connections",
                                  label: "Computers & automation",
                                  content: <div className="space-y-4">{children}</div>,
                              },
                          ]
                        : []),
                    {
                        id: "activity",
                        label: "Security activity",

                        content: (
                            <div className="grid min-w-0 gap-4">
                                <ActivityPanel
                                    client={client}
                                    accountId={account.data.user.id}
                                />
                            </div>
                        ),
                    },
                ]}
            />
            {state.action !== undefined && (
                <AccountActionDialog
                    action={state.action}
                    client={client}
                    email={account.data.user.email}
                    emailVerified={account.data.user.emailVerified}
                    onClose={state.closeAction}
                    onComplete={state.refresh}
                    onRecoveryCodes={state.setRecovery}
                />
            )}
            {state.recovery && (
                <RecoveryCodesDialog
                    codes={state.recovery}
                    onClose={() => state.setRecovery(undefined)}
                />
            )}
        </div>
    );
}
