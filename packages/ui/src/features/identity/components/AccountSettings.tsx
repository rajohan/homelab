import { Settings } from "lucide-react";
import type { ReactNode } from "react";

import {
    ErrorNotice,
    PageHeader,
    QueryStatus,
    SectionContent,
    SectionViews,
} from "../../../index";
import type { IdentityClient } from "../api/IdentityClient";
import { IdentityError } from "../api/IdentityError";
import { useAccountSettings } from "../hooks/useAccountSettings";
import type { AccountSection } from "../types";
import { AccountActionDialog } from "./dialogs/AccountActionDialog";
import { RecoveryCodesDialog } from "./dialogs/RecoveryCodesDialog";
import { AccountIdentityPanel } from "./panels/AccountIdentityPanel";
import { ActivityPanel } from "./panels/ActivityPanel";
import { ApprovedApplicationsPanel } from "./panels/ApprovedApplicationsPanel";
import { PasswordPanel } from "./panels/PasswordPanel";
import { RecoveryCodesPanel } from "./panels/RecoveryCodesPanel";
import { SecurityMethodPanel } from "./panels/SecurityMethodPanel";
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

    const title = <PageHeader icon={Settings} title="Settings" />;
    const signInRequired =
        account.error instanceof IdentityError && account.error.status === 401;
    if (!account.data || signInRequired)
        return (
            <>
                {title}
                <SectionContent label="Account settings">
                    <div className="space-y-3 p-3 sm:p-5">
                        {signInRequired ? (
                            <>
                                <ErrorNotice error={account.error} />
                                <a
                                    href={signInPath}
                                    className="inline-flex min-h-11 items-center rounded text-accent-300 hover:text-link-hover focus-visible:outline-2 focus-visible:outline-accent-300"
                                >
                                    Sign in to continue
                                </a>
                            </>
                        ) : (
                            <QueryStatus
                                query={account}
                                label="Loading account settings…"
                            />
                        )}
                    </div>
                </SectionContent>
            </>
        );
    const data = account.data;
    const panel = (section: AccountSection) => ({
        data,
        onAction: state.setAction,
        notice: state.notice?.section === section ? state.notice.message : undefined,
    });
    return (
        <div className="flex min-h-0 w-full flex-1 flex-col">
            {title}
            <SectionViews
                label="Settings sections"
                notice={account.isError && <ErrorNotice error={account.error} />}
                sections={[
                    {
                        id: "profile",
                        label: "Account",
                        content: <AccountIdentityPanel {...panel("profile")} />,
                    },
                    {
                        id: "sign-in",
                        label: "Sign-in & recovery",
                        content: (
                            <div className="@container/methods">
                                <div className="grid min-w-0 gap-4 @min-[49rem]/methods:grid-cols-2">
                                    <PasswordPanel {...panel("password")} />
                                    <RecoveryCodesPanel {...panel("recovery")} />
                                    <SecurityMethodPanel
                                        kind="webauthn"
                                        {...panel("keys")}
                                    />
                                    <SecurityMethodPanel
                                        kind="totp"
                                        {...panel("authenticators")}
                                    />
                                </div>
                            </div>
                        ),
                    },
                    {
                        id: "access",
                        label: "Sessions & access",
                        content: (
                            <div className="@container/access">
                                <div className="grid min-w-0 items-start gap-4 @min-[53rem]/access:grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)] [&>section>header_h2]:flex [&>section>header_h2]:min-h-11 [&>section>header_h2]:items-center">
                                    <SessionsPanel {...panel("sessions")} />
                                    <ApprovedApplicationsPanel
                                        {...panel("applications")}
                                    />
                                </div>
                            </div>
                        ),
                    },
                    ...extraSections,
                    ...(children
                        ? [
                              {
                                  id: "connections",
                                  label: "Connections",
                                  list: true,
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
