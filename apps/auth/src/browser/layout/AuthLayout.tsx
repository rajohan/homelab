import { AuthFrame } from "@homelab/ui";
import type { ReactNode } from "react";

/**
 * Wrap authentication pages with the appropriate sign-in or recovery navigation.
 * @returns The component's rendered content for its current state.
 */
export function AuthLayout({
    title,
    description,
    children,
    footer,
    recovery = false,
    authenticated = false,
}: {
    readonly title: string;
    readonly description?: ReactNode;
    readonly children: ReactNode;
    readonly footer?: ReactNode;
    readonly recovery?: boolean;
    readonly authenticated?: boolean;
}) {
    const signedOut = recovery
        ? ["/sign-in", "Return to sign in"]
        : ["/forgot-password", "Forgot your password?"];
    const [href, label] = authenticated
        ? ["/account", "Manage account security"]
        : signedOut;
    return (
        <AuthFrame
            title={title}
            description={description}
            footer={
                footer === undefined ? (
                    <a
                        className="-my-3 flex min-h-11 items-center justify-center rounded text-accent-300 underline-offset-4 hover:text-accent-200 hover:underline focus-visible:outline-2 focus-visible:outline-accent-300"
                        href={href}
                    >
                        {label}
                    </a>
                ) : (
                    footer
                )
            }
        >
            {children}
        </AuthFrame>
    );
}
