import { authResetPassword } from "@homelab/contracts/generated/httpValidators";
import { ErrorNotice, SuccessNotice } from "@homelab/ui";
import { PasswordForm } from "@homelab/ui/identity";
import { useState } from "react";

import { AuthLayout } from "../layout/AuthLayout";
import type { AuthPageProps } from "../types";
/**
 * Redeem an email reset proof and collect a validated replacement password.
 * @returns The component's rendered content for its current state.
 */
export function ResetPasswordPage({ client, token }: AuthPageProps) {
    const [notice, setNotice] = useState("");
    return (
        <AuthLayout title="Choose a new password" recovery>
            {notice && <SuccessNotice>{notice}</SuccessNotice>}
            {!notice && token && (
                <PasswordForm
                    submitLabel="Reset password"
                    onSubmit={async (values) => {
                        await client.request(authResetPassword, {
                            token,
                            password: values.newPassword ?? "",
                        });
                        setNotice(
                            "Your password was reset. Sign in using your existing two-factor method."
                        );
                    }}
                />
            )}
            {!notice && !token && (
                <ErrorNotice
                    error={
                        new Error(
                            "This reset link is missing its token. Request another email."
                        )
                    }
                />
            )}
        </AuthLayout>
    );
}
