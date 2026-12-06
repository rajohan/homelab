import { SecurityPrompt, SecuritySetupSettings } from "@homelab/ui/identity";
import type { IdentityClient } from "@homelab/ui/identity/client";
import { useEffect } from "react";

/**
 * Show an account without a security method the security methods of account settings
 * and nothing else of the dashboard, so it registers its first one.
 * @returns The setup page, at the address of Settings.
 */
export function SecuritySetupPage({
    client,
    onSignedOut,
}: {
    readonly client: IdentityClient;
    readonly onSignedOut: () => void;
}) {
    // The security methods belong to Settings, whatever page the sign-in started from.
    useEffect(() => {
        if (globalThis.location.pathname !== "/settings")
            globalThis.history.replaceState(null, "", "/settings");
    }, []);
    return (
        <main className="mx-auto min-h-dvh w-full max-w-5xl p-4 sm:p-6">
            <SecuritySetupSettings
                client={client}
                // Registering ended the sign-in the dashboard had. Sign in again for
                // the session that is now verified.
                onComplete={() =>
                    globalThis.location.assign("/login?returnTo=%2Fsettings")
                }
                onSignedOut={onSignedOut}
            />
            <SecurityPrompt client={client} />
        </main>
    );
}
