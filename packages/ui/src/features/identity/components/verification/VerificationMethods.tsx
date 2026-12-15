import { passwordPolicy } from "@homelab/contracts";
import {
    authProvePassword,
    authProveRecovery,
    authProveTotp,
} from "@homelab/contracts/generated/httpValidators";
import { useQuery } from "@tanstack/react-query";
import { KeyRound, Smartphone } from "lucide-react";
import { type ReactNode, useLayoutEffect, useRef, useState } from "react";

import {
    ActionGroup,
    Button,
    ErrorNotice,
    FieldsForm,
    LoadingState,
    readFailed,
    RetryNotice,
} from "../../../../index";
import type { IdentityClient } from "../../api/IdentityClient";

/**
 * Offer the current account's available step-up methods and report successful proof.
 * @returns The component's rendered content for its current state.
 */
export function VerificationMethods({
    client,
    onVerified,
    renderFrame,
}: {
    client: IdentityClient;
    onVerified: () => void;
    renderFrame?: (content: ReactNode, description: string) => ReactNode;
}) {
    const methods = useQuery({
        queryKey: ["identity", "methods"],
        queryFn: () => client.session(),
        staleTime: 0,
        retry: false,
    });
    const [codeMethod, setCodeMethod] = useState<"totp" | "recovery" | undefined>();
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState<unknown>();
    const step = useRef<HTMLDivElement>(null);
    const lastMethod = useRef<typeof codeMethod>(undefined);
    useLayoutEffect(() => {
        // Move focus only when switching steps, never on a background session read.
        const previous = lastMethod.current;
        lastMethod.current = codeMethod;
        if (codeMethod === previous) return;
        const target = codeMethod ? 'input[name="code"]' : `button[value="${previous}"]`;
        step.current?.querySelector<HTMLElement>(target)?.focus();
    }, [codeMethod]);
    function frame(
        content: ReactNode,
        description = "Choose a verification method to finish signing in."
    ): ReactNode {
        const controls = <div ref={step}>{content}</div>;
        return renderFrame ? renderFrame(controls, description) : controls;
    }
    if (!methods.isSuccess)
        return frame(
            readFailed(methods) ? (
                <RetryNotice query={methods} />
            ) : (
                <LoadingState label="Loading verification methods…" size="sm" />
            )
        );
    const available = methods.data.methods;
    if (available.length === 0)
        return frame(
            <FieldsForm
                fields={[
                    {
                        name: "password",
                        label: "Current password",
                        placeholder: "Enter your current password",
                        type: "password",
                        autoComplete: "current-password",
                        minimum: passwordPolicy.minimumLength,
                    },
                ]}
                submitLabel="Verify password"
                onSubmit={async (value) => {
                    await client.request(authProvePassword, {
                        password: value.password ?? "",
                    });
                    onVerified();
                }}
            />,
            "Enter your password to verify your identity."
        );
    if (
        codeMethod &&
        (codeMethod === "totp"
            ? available.includes("totp")
            : methods.data.recoveryAvailable)
    )
        return frame(
            <FieldsForm
                key={codeMethod}
                onCancel={() => setCodeMethod(undefined)}
                cancelLabel="Use another method"
                fields={[
                    {
                        name: "code",
                        minimum: codeMethod === "totp" ? 6 : 1,
                        validate: (value) =>
                            codeMethod === "totp" && !/^\d{6}$/.test(value)
                                ? "Enter a 6-digit code."
                                : undefined,
                        placeholder:
                            codeMethod === "totp"
                                ? "6-digit code"
                                : "Enter a recovery code",
                        label:
                            codeMethod === "totp"
                                ? "Authenticator code"
                                : "Recovery code",
                        autoComplete: "one-time-code",
                        maximum: codeMethod === "totp" ? 6 : 64,
                    },
                ]}
                submitLabel="Verify"
                onSubmit={async (value) => {
                    await client.request(
                        codeMethod === "totp" ? authProveTotp : authProveRecovery,
                        {
                            code: value.code?.trim() ?? "",
                        }
                    );
                    onVerified();
                }}
            />,
            codeMethod === "totp"
                ? "Enter a 6-digit code from your authenticator app."
                : "Enter one of your unused recovery codes."
        );
    return frame(
        <div className="grid grid-cols-1 gap-3">
            {error !== undefined && <ErrorNotice error={error} />}
            <ActionGroup stacked>
                {available.includes("webauthn") && (
                    <Button
                        icon={KeyRound}
                        disabled={busy}
                        onClick={() => {
                            setBusy(true);
                            setError(undefined);
                            void client
                                .securityKeyProof()
                                .then(onVerified)
                                .catch(setError)
                                .finally(() => setBusy(false));
                        }}
                    >
                        {busy ? "Waiting for your security key…" : "Use security key"}
                    </Button>
                )}
                {available.includes("totp") && (
                    <Button
                        icon={Smartphone}
                        value="totp"
                        variant={available.includes("webauthn") ? "secondary" : "primary"}
                        disabled={busy}
                        onClick={() => setCodeMethod("totp")}
                    >
                        Use authenticator app
                    </Button>
                )}
                {methods.data.recoveryAvailable && (
                    <Button
                        icon={KeyRound}
                        value="recovery"
                        variant="ghost"
                        disabled={busy}
                        onClick={() => setCodeMethod("recovery")}
                    >
                        Use recovery code
                    </Button>
                )}
            </ActionGroup>
        </div>
    );
}
