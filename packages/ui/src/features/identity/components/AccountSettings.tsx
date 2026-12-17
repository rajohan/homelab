import { Settings } from "lucide-react";
import type { ReactNode } from "react";

import {
    ErrorNotice,
    LoadingState,
    PageHeader,
    readFailed,
    RetryNotice,
    SectionViews,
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
    extraSections = [],
    children,
}: {
    client: IdentityClient;
    signInPath?: string;
    extraSections?: readonly { id: string; label: string; content: ReactNode }[];
    children?: ReactNode;
}) {
    const state = useAccountSettings(client),
        { account } = state;
    if (account.isPending && !readFailed(account))
        return <LoadingState label="Loading account settings…" />;
    const signInRequired =
        account.error instanceof IdentityError && account.error.status === 401;
    if (!account.data || signInRequired)
        return (
            <>
                <PageHeader icon={Settings} title="Settings" />
                {signInRequired ? (
                    <div className="space-y-3">
                        <ErrorNotice error={account.error} />
                        <a
                            href={signInPath}
                            className="inline-flex min-h-11 items-center rounded text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                        >
                            Sign in to continue
                        </a>
                    </div>
                ) : (
                    <RetryNotice query={account} />
                )}
            </>
        );
    return (
        <div className="flex min-h-0 w-full flex-1 flex-col">
            <PageHeader icon={Settings} title="Settings" />
            <SectionViews
                label="Settings sections"
                notice={account.isError && <ErrorNotice error={account.error} />}
                sections={[
                    {
                        id: "profile",
                        label: "Account",
                        content: (
                            <>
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
                            </>
                        ),
                    },
                    {
                        id: "sign-in",
                        label: "Sign-in & recovery",
                        content: (
                            <>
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
                            </>
                        ),
                    },
                    {
                        id: "access",
                        label: "Sessions & access",
                        content: (
                            <>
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
                            </>
                        ),
                    },
                    ...extraSections,
                    ...(children
                        ? [
                              {
                                  id: "connections",
                                  label: "Connections",
                                  content: children,
                              },
                          ]
                        : []),
                    {
                        id: "activity",
                        list: true,
                        label: "Security activity",
                        content: (
                            <ActivityPanel
                                client={client}
                                accountId={account.data.user.id}
                            />
                        ),
                    },
                ]}
            />
            {state.action !== undefined && (
                <AccountActionDialog
                    action={state.action}
                    client={client}
                    account={account.data}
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
