import { authResetPassword } from "@homelab/contracts/generated/httpValidators";
import { buttonStyles, ErrorNotice, SuccessNotice } from "@homelab/ui";
import { PasswordForm } from "@homelab/ui/identity";
import { Mail } from "lucide-react";
import { useState } from "react";

import { AuthLayout } from "../layout/AuthLayout";
import type { AuthPageProps } from "../types";
/**
 * Redeem an email reset proof and collect a validated replacement password.
 * @returns The component's rendered content for its current state.
 */
export function ResetPasswordPage({ client, token }: AuthPageProps) {
    const [reset, setReset] = useState(false);
    if (!token) {
        return (
            <AuthLayout title="Reset your password" recovery>
                <ErrorNotice error={new Error("This reset link is incomplete.")} />
                <a href="/forgot-password" className={buttonStyles({ fullWidth: true })}>
                    <Mail size={16} aria-hidden="true" className="shrink-0" />
                    Request a new link
                </a>
            </AuthLayout>
        );
    }
    return (
        <AuthLayout title={reset ? "Password updated" : "Choose a new password"} recovery>
            {reset ? (
                <SuccessNotice>
                    Sign in with your new password. Your security methods are unchanged.
                </SuccessNotice>
            ) : (
                <PasswordForm
                    submitLabel="Reset password"
                    onSubmit={async (values) => {
                        await client.request(authResetPassword, {
                            token,
                            password: values.newPassword ?? "",
                        });
                        setReset(true);
                    }}
                />
            )}
        </AuthLayout>
    );
}
