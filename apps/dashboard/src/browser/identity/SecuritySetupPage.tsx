import { SecurityPrompt, SecuritySetupSettings } from "@homelab/ui/identity";
import type { IdentityClient } from "@homelab/ui/identity/client";
import { useEffect } from "react";

// Both ways out of the setup start a new dashboard sign-in. After registering, Auth still
// has the session, now verified, and returns at once. After signing out it has none and
// shows its sign-in page.
const signIn = () => globalThis.location.assign("/login?returnTo=%2Fsettings");

/**
 * Show an account without a security method the security methods of account settings
 * and nothing else of the dashboard, so it registers its first one.
 * @returns The setup page, at the address of Settings.
 */
export function SecuritySetupPage({ client }: { readonly client: IdentityClient }) {
    // The security methods belong to Settings, whatever page the sign-in started from.
    useEffect(() => {
        if (globalThis.location.pathname !== "/settings")
            globalThis.history.replaceState(null, "", "/settings");
    }, []);
    return (
        <>
            <SecuritySetupSettings
                client={client}
                // Registering ended the sign-in the dashboard had.
                onComplete={signIn}
                onSignedOut={signIn}
            />
            <SecurityPrompt client={client} />
        </>
    );
}
