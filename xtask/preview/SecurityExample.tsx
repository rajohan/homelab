import { IdentityClient } from "@homelab/ui/identity/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useState } from "react";

import { SecurityPanel } from "../../apps/dashboard/src/browser/features/security/SecurityPanel";
import { securityOverview } from "../../apps/dashboard/src/browser/features/security/securityQuery";
import { IdentityClientContext } from "../../apps/dashboard/src/browser/identity/IdentityClientContext";
import { securityDemo, type SecurityState } from "./securityDemo";

/** Show the real Security section from a local status. Nothing is fetched, and a change has nowhere to go.
 * @param props - The mode or data condition to show.
 * @returns The section as Incidents shows it.
 */
export function SecurityExample({ state }: { readonly state: SecurityState }) {
    const [queries] = useState(() => {
        const client = new QueryClient({
            defaultOptions: { queries: { enabled: false } },
        });
        client.setQueryData(securityOverview.queryKey, securityDemo(state));
        return client;
    });
    const [identity] = useState(() => new IdentityClient());
    return (
        <QueryClientProvider client={queries}>
            <IdentityClientContext value={identity}>
                <SecurityPanel />
            </IdentityClientContext>
        </QueryClientProvider>
    );
}
