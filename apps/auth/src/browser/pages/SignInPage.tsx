import { Button, ErrorNotice, LoadingState, SuccessNotice } from "@homelab/ui";
import { useIdentitySession, VerificationMethods } from "@homelab/ui/identity";
import { useQueryClient } from "@tanstack/react-query";
import { RotateCcw } from "lucide-react";
import { useEffect, useState } from "react";

import { AccountActions } from "../components/AccountActions";
import { SecuritySetupNotice } from "../components/SecuritySetupNotice";
import { SignedInActions } from "../components/SignedInActions";
import { SignInForm } from "../components/SignInForm";
import { SignInRedirect } from "../components/SignInRedirect";
import { AuthLayout } from "../layout/AuthLayout";
import type { AuthPageProps } from "../types";

/**
 * Coordinate password and MFA verification, returning completed sign-ins to their app.
 * @returns Authentication progress or the account menu for a direct signed-in visit.
 */
export function SignInPage({ client, address }: AuthPageProps) {
    const queryClient = useQueryClient();
    const session = useIdentitySession(client);
    const [completed, setCompleted] = useState(false);
    // An application asked for a new sign-in while this browser is still signed in.
    const [signInAgain, setSignInAgain] = useState(false);
    // An application other than the dashboard refused an account without a security
    // method.
    const [setupRefused, setSetupRefused] = useState(false);
    const [emailVerified] = useState(() => {
        try {
            return sessionStorage.getItem("homelab.email-verified") === "true";
        } catch {
            return false;
        }
    });
    useEffect(() => {
        try {
            sessionStorage.removeItem("homelab.email-verified");
        } catch {
            // The notice is optional when browser storage is unavailable.
        }
    }, []);
    const identityKey =
        session.data?.sessionId ??
        session.data?.userId ??
        session.data?.username ??
        "anonymous";
    const handoff =
        completed ||
        address.pathname === "/sso" ||
        address.searchParams.has("interaction");

    async function refresh(): Promise<void> {
        await queryClient.invalidateQueries({ queryKey: ["identity"] });
    }
    async function finish(): Promise<void> {
        setCompleted(true);
        await refresh();
        setSignInAgain(false);
    }
    // This comes before the setup below: a session that may only register its first
    // method can be asked to sign in again too, and the handoff would wait forever.
    if (
        !session.isError &&
        (session.data?.authenticated || session.data?.setupRequired) &&
        signInAgain
    ) {
        return (
            <AuthLayout
                key={identityKey}
                title="Sign in again"
                description="This application asks you to sign in again. You stay signed in if you leave this page."
            >
                <SignInForm client={client} onComplete={finish} />
            </AuthLayout>
        );
    }
    // An account without a security method registers its first one in the dashboard's
    // settings. A sign-in that the dashboard started continues there; any other one
    // explains where to go.
    if (!session.isError && session.data?.setupRequired) {
        if (address.searchParams.has("interaction") && !setupRefused)
            return (
                <SignInRedirect
                    key={identityKey + address.href}
                    client={client}
                    address={address}
                    onSignedOut={refresh}
                    onLoginRequired={() => setSignInAgain(true)}
                    onRefused={() => setSetupRefused(true)}
                />
            );
        return (
            <SecuritySetupNotice
                key={identityKey}
                client={client}
                onSignedOut={async () => {
                    setSetupRefused(false);
                    await refresh();
                }}
            />
        );
    }
    if (!session.isError && session.data?.mfaRequired) {
        return (
            <VerificationMethods
                key={identityKey}
                client={client}
                onVerified={() => void finish()}
                renderFrame={(content, description) => (
                    <AuthLayout title="Verify your identity" description={description}>
                        <div className="space-y-4">
                            {content}
                            <AccountActions client={client} onSignedOut={refresh} />
                        </div>
                    </AuthLayout>
                )}
            />
        );
    }
    if (!session.isError && session.data?.authenticated && handoff && !signInAgain) {
        return (
            <SignInRedirect
                key={identityKey + address.href}
                client={client}
                address={address}
                onSignedOut={refresh}
                onLoginRequired={() => setSignInAgain(true)}
            />
        );
    }
    const description = session.data?.authenticated ? (
        <>
            Signed in as{" "}
            <strong className="font-semibold text-primary-200">
                {session.data.username}
            </strong>
            .
        </>
    ) : undefined;
    return (
        <AuthLayout
            key={identityKey}
            description={description}
            authenticated={session.data?.authenticated ?? false}
            title={session.data?.authenticated ? "Your account" : "Sign in"}
        >
            {emailVerified && (
                <SuccessNotice>Your email has been verified.</SuccessNotice>
            )}
            {session.isPending && (
                <LoadingState label="Checking your session…" size="sm" />
            )}
            {session.isError && (
                <div className="space-y-3">
                    <ErrorNotice error={session.error} />
                    <Button icon={RotateCcw} fullWidth onClick={() => void refresh()}>
                        Try again
                    </Button>
                </div>
            )}
            {!session.isError && session.data?.authenticated && (
                <SignedInActions client={client} onRefresh={refresh} />
            )}
            {!session.isError &&
                session.data &&
                !session.data.authenticated &&
                !session.data.mfaRequired && (
                    <SignInForm client={client} onComplete={finish} />
                )}
        </AuthLayout>
    );
}
