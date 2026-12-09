import { AuthFrame, Button } from "@homelab/ui";
import { EyeOff, LogIn } from "lucide-react";
import { useState } from "react";

import { closeVerificationWindow } from "./desktopClient";
/** Show only a sign-in choice when a standalone confirmation has no authenticated identity.
 * @returns An optional way to sign in, or leave this view without changing the pending action.
 */
export function BrowserVerificationSignIn({
    id,
    login,
}: {
    readonly id: string;
    readonly login: string;
}) {
    const [closed, setClosed] = useState(false);
    if (closed) return <main className="p-4">Verification closed.</main>;
    return (
        <AuthFrame title="Browser verification">
            <p>Sign in to review this browser action.</p>
            <Button icon={LogIn} fullWidth onClick={() => location.assign(login)}>
                Sign in
            </Button>
            <Button
                icon={EyeOff}
                fullWidth
                variant="secondary"
                onClick={() => {
                    setClosed(true);
                    closeVerificationWindow(id);
                }}
            >
                Dismiss
            </Button>
        </AuthFrame>
    );
}
