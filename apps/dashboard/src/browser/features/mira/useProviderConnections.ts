import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import {
    type ConnectionView,
    describeConnection,
    type ProviderConnection,
} from "./providerConnection";
import type { ChatgptConnectionState } from "./useChatgptConnection";

/** Follow Mira's runtime status and every provider account it runs on.
 * @param auth - The operator's sign-in, which shows its own account.
 * @returns The runtime status query, and each account with how the dashboard shows it.
 */
export function useProviderConnections(auth: ChatgptConnectionState) {
    const status = useQuery({
        queryKey: ["operations", "mira", "status"],
        queryFn: ({ signal }) => api.mira.status.query(undefined, { signal }),
        refetchInterval: 15_000,
    });
    const runtime = status.isError ? undefined : status.data;
    const reported = runtime?.providers ?? [];
    const own = auth.data?.account;
    // The account signed in here has a status of its own, so it is listed before the
    // runtime status is read or has reported it.
    const accounts: readonly ProviderConnection[] =
        own && !reported.some((account) => account.provider === own.provider)
            ? [own, ...reported]
            : reported;
    const connections = accounts.map((account) => {
        const view: ConnectionView =
            account.provider === own?.provider
                ? auth
                : describeConnection(account, runtime?.online, false);
        return { account, view };
    });
    return { status, runtime, connections };
}
