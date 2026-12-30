import { SectionContent } from "@homelab/ui";
import { IdentityClient } from "@homelab/ui/identity/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
    createMemoryHistory,
    createRootRoute,
    createRouter,
    RouterProvider,
} from "@tanstack/react-router";
import { useId, useState } from "react";

import { SecurityPanel } from "../../apps/dashboard/src/browser/features/security/SecurityPanel";
import {
    routerReport,
    securityOverview,
} from "../../apps/dashboard/src/browser/features/security/securityQuery";
import { IdentityClientContext } from "../../apps/dashboard/src/browser/identity/IdentityClientContext";
import {
    requestDemo,
    routerDemo,
    securityDemo,
    type SecurityState,
} from "./securityDemo";

/** Show the real Security section from a local status. Nothing is fetched, and a change has nowhere to go.
 * The section links to other pages, so it is shown inside a router of its own that has no other page.
 * @param props - The mode or data condition to show.
 * @returns The section as Incidents shows it.
 */
export function SecurityExample({ state }: { readonly state: SecurityState }) {
    const prefix = useId();
    const [overview] = useState(() => securityDemo(state));
    const [queries] = useState(() => {
        const client = new QueryClient({
            defaultOptions: { queries: { enabled: false } },
        });
        client.setQueryDefaults(["edge-requests"], { enabled: true });
        client.setQueryData(securityOverview.queryKey, overview);
        client.setQueryData(routerReport.queryKey, routerDemo(state));
        return client;
    });
    const [identity] = useState(() => new IdentityClient());
    const [router] = useState(() =>
        createRouter({
            routeTree: createRootRoute({
                component: () => (
                    <SecurityPanel
                        triggerPrefix={prefix}
                        loadRequests={requestDemo(overview)}
                    />
                ),
            }),
            history: createMemoryHistory(),
        })
    );
    return (
        <QueryClientProvider client={queries}>
            <IdentityClientContext value={identity}>
                <div className="flex h-[calc(100dvh-2rem)] min-w-0 flex-col">
                    <SectionContent label="Security">
                        <RouterProvider router={router} />
                    </SectionContent>
                </div>
            </IdentityClientContext>
        </QueryClientProvider>
    );
}
