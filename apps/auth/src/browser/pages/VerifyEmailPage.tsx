import { authVerifyEmail } from "@homelab/contracts/generated/httpValidators";
import { buttonStyles, ErrorNotice, LoadingState } from "@homelab/ui";
import { Settings } from "lucide-react";
import { useEffect, useRef, useState } from "react";

import { AuthLayout } from "../layout/AuthLayout";
import type { AuthPageProps } from "../types";
/**
 * Redeem a verification link once in the browser, then return to the account entry page.
 * @returns Verification progress or an actionable failure without an extra confirmation button.
 */
export function VerifyEmailPage({ client, token }: AuthPageProps) {
    const [verificationError, setError] = useState<unknown>();
    const pending = useRef<
        | {
              client: AuthPageProps["client"];
              token: string;
              promise: Promise<unknown>;
          }
        | undefined
    >(undefined);
    useEffect(() => {
        if (!token) return;
        const lifecycle = { active: true };
        // Strict Mode repeats effect setup. The one-use proof must not be submitted twice.
        if (pending.current?.client !== client || pending.current.token !== token)
            pending.current = {
                client,
                token,
                promise: client.request(authVerifyEmail, { token }),
            };
        void pending.current.promise.then(
            () => {
                if (!lifecycle.active) return;
                try {
                    sessionStorage.setItem("homelab.email-verified", "true");
                } catch {
                    // Storage privacy settings must not prevent a completed verification.
                }
                globalThis.location.replace("/");
                return;
            },
            (error: unknown) => {
                if (lifecycle.active) setError(error);
            }
        );
        return () => {
            lifecycle.active = false;
        };
    }, [client, token]);
    return (
        <AuthLayout
            title="Verify your email"
            description="Confirm the email address for your Homelab account."
            footer={null}
        >
            {(Boolean(verificationError) || !token) && (
                <div className="space-y-3">
                    <ErrorNotice
                        error={
                            new Error(
                                "The verification failed or expired. You can request a new verification link in account settings."
                            )
                        }
                    />
                    <a href="/account" className={buttonStyles({ fullWidth: true })}>
                        <Settings size={16} aria-hidden="true" className="shrink-0" />
                        Account settings
                    </a>
                </div>
            )}
            {!verificationError && token && <LoadingState label="Verifying your email" />}
        </AuthLayout>
    );
}
