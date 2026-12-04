import { AppErrorBoundary, useOverlayScrollbars } from "@homelab/ui";
import { type QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { RouterProvider } from "@tanstack/react-router";

import { DashboardEventRefresh } from "./api/DashboardEventRefresh";
import { BrowserVerificationDialog } from "./features/mira/BrowserVerificationDialog";
import { BrowserVerificationSignIn } from "./features/mira/BrowserVerificationSignIn";
import { IdentityBoundary } from "./identity/IdentityBoundary";
import type { createDashboardRouter } from "./router";

/**
 * Compose query state, identity verification, routing and top-level error handling.
 * @returns The component's rendered content for its current state.
 */
export function DashboardApp({
    router,
    queryClient,
}: {
    router: ReturnType<typeof createDashboardRouter>;
    queryClient: QueryClient;
}) {
    useOverlayScrollbars();
    const verification = globalThis.location.pathname.match(
        /^\/browser-verification\/([a-f\d]{8}-[a-f\d]{4}-[a-f\d]{4}-[a-f\d]{4}-[a-f\d]{12})$/u
    )?.[1];
    return (
        <AppErrorBoundary>
            <QueryClientProvider client={queryClient}>
                <IdentityBoundary
                    {...(verification && {
                        signedOut: (login: string) => (
                            <BrowserVerificationSignIn id={verification} login={login} />
                        ),
                    })}
                >
                    {verification ? (
                        <BrowserVerificationDialog
                            key={verification}
                            id={verification}
                            standalone
                        />
                    ) : (
                        <>
                            <DashboardEventRefresh />
                            <RouterProvider router={router} />
                        </>
                    )}
                </IdentityBoundary>
            </QueryClientProvider>
        </AppErrorBoundary>
    );
}
