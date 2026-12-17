import type { ReactNode } from "react";

import { Brand } from "../Brand/Brand";
import { Card } from "../Card/Card";

/**
 * Provide the shared responsive frame for sign-in and account-recovery screens.
 * @returns The component's rendered content for its current state.
 */
export function AuthFrame({
    title,
    description,
    children,
    footer,
}: {
    readonly title: string;
    readonly description?: ReactNode;
    readonly children: ReactNode;
    readonly footer?: ReactNode;
}) {
    return (
        <main
            data-ui="auth-frame"
            className="flex min-h-dvh flex-col items-center justify-center bg-primary-950 px-4 py-10 sm:py-16"
        >
            <div className="w-full max-w-108">
                <div className="mb-6 flex justify-center">
                    <Brand subtitle="Homelab Identity" />
                </div>
                <Card className="overflow-hidden p-0 shadow-xl shadow-black/10 sm:p-0">
                    <div className="border-b border-primary-700 bg-surface-heading p-5 sm:px-7 sm:py-6">
                        <h1 className="text-2xl font-semibold tracking-tight">{title}</h1>
                        {description && (
                            <p className="mt-2 text-sm leading-6 wrap-anywhere text-primary-400">
                                {description}
                            </p>
                        )}
                    </div>
                    <div className="space-y-5 p-5 sm:p-7">{children}</div>
                    {footer && (
                        <div className="border-t border-primary-700 bg-surface-panel px-6 py-4 text-center text-sm">
                            {footer}
                        </div>
                    )}
                </Card>
            </div>
        </main>
    );
}
