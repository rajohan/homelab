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
import { routerDemo, securityDemo, type SecurityState } from "./securityDemo";

/** Show the real Security section from a local status. Nothing is fetched, and a change has nowhere to go.
 * The section links to other pages, so it is shown inside a router of its own that has no other page.
 * @param props - The mode or data condition to show.
 * @returns The section as Incidents shows it.
 */
export function SecurityExample({ state }: { readonly state: SecurityState }) {
    const prefix = useId();
    const [queries] = useState(() => {
        const client = new QueryClient({
            defaultOptions: { queries: { enabled: false } },
        });
        client.setQueryData(securityOverview.queryKey, securityDemo(state));
        client.setQueryData(routerReport.queryKey, routerDemo(state));
        return client;
    });
    const [identity] = useState(() => new IdentityClient());
    const [router] = useState(() =>
        createRouter({
            routeTree: createRootRoute({
                component: () => <SecurityPanel triggerPrefix={prefix} />,
            }),
            history: createMemoryHistory(),
        })
    );
    return (
        <QueryClientProvider client={queries}>
            <IdentityClientContext value={identity}>
                <SectionContent label="Security">
                    <RouterProvider router={router} />
                </SectionContent>
            </IdentityClientContext>
        </QueryClientProvider>
    );
}
