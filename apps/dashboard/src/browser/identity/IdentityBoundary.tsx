import { ActionGroup, AuthFrame, Button, LoadingState, Redirect } from "@homelab/ui";
import { SecurityPrompt, useIdentitySession } from "@homelab/ui/identity";
import { IdentityClient } from "@homelab/ui/identity/client";
import { RotateCw } from "lucide-react";
import { type ReactNode, useState } from "react";

import { AuthorizationDeclined } from "./AuthorizationDeclined";
import { IdentityClientContext } from "./IdentityClientContext";
import { SecuritySetupPage } from "./SecuritySetupPage";
/**
 * Render private dashboard content only while the current session is verified.
 * @returns The component's rendered content for its current state.
 */
export function IdentityBoundary({
    children,
    signedOut,
}: {
    children: ReactNode;
    signedOut?: (login: string) => ReactNode;
}) {
    const [client] = useState(() => new IdentityClient());
    const session = useIdentitySession(client);
    // An account without a security method gets only the security methods of account
    // settings and can use nothing else. Registering ends this sign-in, so the setup
    // stays on screen until the recovery codes, which are shown once, are saved.
    const [settingUp, setSettingUp] = useState(false);
    if (session.data?.setupRequired && !settingUp) setSettingUp(true);
    if (globalThis.location.pathname === "/auth/declined")
        return <AuthorizationDeclined />;
    if (settingUp)
        return (
            <SecuritySetupPage
                client={client}
                onSignedOut={() => {
                    setSettingUp(false);
                    void session.refetch();
                }}
            />
        );
    if (session.isPending)
        return (
            <main className="flex min-h-dvh items-center justify-center p-4">
                <LoadingState label="Verifying your session…" />
            </main>
        );
    if (session.isError)
        return (
            <AuthFrame title="Welcome to Homelab">
                <p className="text-sm leading-6 text-primary-300">
                    The identity service is unavailable. Your session has not been
                    verified.
                </p>
                <ActionGroup stretch={false}>
                    <Button
                        icon={RotateCw}
                        onClick={() => {
                            void session.refetch();
                        }}
                    >
                        Try again
                    </Button>
                </ActionGroup>
            </AuthFrame>
        );
    if (!session.data.authenticated) {
        const { pathname, search, hash } = globalThis.location;
        const query = new URLSearchParams({ returnTo: pathname + search + hash });
        const login = "/login?" + query.toString();
        if (signedOut) return signedOut(login);
        return (
            <main className="flex min-h-dvh items-center justify-center p-4">
                <Redirect to={login} label="Taking you to sign-in…" />
            </main>
        );
    }
    return (
        <IdentityClientContext
            value={client}
            key={
                session.data.sessionId ??
                session.data.userId ??
                session.data.username ??
                "authenticated"
            }
        >
            {children}
            <SecurityPrompt client={client} />
        </IdentityClientContext>
    );
}
