import { Button } from "@homelab/ui";
import {
    AuthenticatorDialog,
    RecoveryCodesDialog,
    SecurityKeyDialog,
    SecurityPrompt,
} from "@homelab/ui/identity";
import type { IdentityClient } from "@homelab/ui/identity/client";
import { ArrowRight, KeyRound, Smartphone } from "lucide-react";
import { useState } from "react";

import { AuthLayout } from "../layout/AuthLayout";
import { AccountActions } from "./AccountActions";

/**
 * Register the first security method of an account that has none. Such an account can do
 * nothing else until one exists.
 * @returns The method choice, its enrollment dialog and the new recovery codes.
 */
export function SecuritySetup({
    client,
    onComplete,
    onSignedOut,
}: {
    readonly client: IdentityClient;
    readonly onComplete: () => Promise<void>;
    readonly onSignedOut: () => Promise<void>;
}) {
    const [method, setMethod] = useState<"totp" | "webauthn">();
    const [enrolled, setEnrolled] = useState(false);
    const [codes, setCodes] = useState<readonly string[]>();
    const dialog = {
        client,
        onClose: () => {
            client.cancelActions();
            setMethod(undefined);
        },
        // The session becomes signed in with the first method. Continuing waits until
        // the recovery codes, which are shown once, have been saved.
        onComplete: () => {
            setMethod(undefined);
            setEnrolled(true);
            return Promise.resolve();
        },
        onRecoveryCodes: setCodes,
    };
    return (
        <AuthLayout
            title="Set up two-step verification"
            description="Your account needs a security method before you can continue."
            footer={null}
        >
            <div className="space-y-4">
                {enrolled ? (
                    <Button icon={ArrowRight} fullWidth onClick={() => void onComplete()}>
                        Continue
                    </Button>
                ) : (
                    <>
                        <Button
                            icon={Smartphone}
                            fullWidth
                            onClick={() => setMethod("totp")}
                        >
                            Add authenticator app
                        </Button>
                        <Button
                            icon={KeyRound}
                            variant="secondary"
                            fullWidth
                            onClick={() => setMethod("webauthn")}
                        >
                            Add security key
                        </Button>
                    </>
                )}
                <AccountActions client={client} onSignedOut={onSignedOut} />
            </div>
            {method === "totp" && <AuthenticatorDialog {...dialog} />}
            {method === "webauthn" && <SecurityKeyDialog {...dialog} />}
            {codes && (
                <RecoveryCodesDialog
                    codes={codes}
                    // Setup finishes only when the operator says the codes are saved.
                    confirmOnly
                    onClose={() => {
                        setCodes(undefined);
                        void onComplete();
                    }}
                />
            )}
            <SecurityPrompt client={client} />
        </AuthLayout>
    );
}
