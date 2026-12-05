import { authRequestReset } from "@homelab/contracts/generated/httpValidators";
import { FieldsForm, SuccessNotice } from "@homelab/ui";
import { useState } from "react";

import { AuthLayout } from "../layout/AuthLayout";
import type { AuthPageProps } from "../types";
/**
 * Request a password-reset email without revealing whether the account exists.
 * @returns The component's rendered content for its current state.
 */
export function ForgotPasswordPage({ client }: AuthPageProps) {
    const [notice, setNotice] = useState("");
    return (
        <AuthLayout title="Reset your password" recovery>
            {notice ? (
                <SuccessNotice>{notice}</SuccessNotice>
            ) : (
                <FieldsForm
                    fields={[
                        {
                            name: "username",
                            label: "Username",
                            placeholder: "Enter your username",
                            autoComplete: "username",
                            maximum: 100,
                        },
                    ]}
                    submitLabel="Send reset link"
                    onSubmit={async (values) => {
                        await client.request(authRequestReset, {
                            username: values.username ?? "",
                        });
                        setNotice(
                            "If your account has a verified email, a reset link will be sent."
                        );
                    }}
                />
            )}
        </AuthLayout>
    );
}
