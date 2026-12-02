import { queryRefresh } from "@homelab/ui";
import {
    createTRPCClient,
    httpBatchLink,
    httpLink,
    splitLink,
    TRPCClientError,
} from "@trpc/client";
import superjson from "superjson";

import type { AppRouter } from "../../server/api/router";

const transport = {
    url: "/api/trpc",
    transformer: superjson,
    headers: { "X-Homelab-Passive": "1" },
};

/** Identify a server rejection that can be retried after fresh operator verification.
 * @param error - Failure returned by a dashboard procedure.
 * @returns Whether verification must precede the mutation.
 */
export function requiresStepUp(error: unknown) {
    return error instanceof TRPCClientError && error.message === "STEP_UP_REQUIRED";
}

export const api = createTRPCClient<AppRouter>({
    links: [
        splitLink({
            // Paginated queries, transcript refreshes and browser verification run independently.
            condition: ({ path, input }) =>
                path.startsWith("mira.conversations.") ||
                path === "mira.browser.verification" ||
                path === "mira.runs.list" ||
                (typeof input === "object" &&
                    input !== null &&
                    "sort" in input &&
                    Boolean(input.sort)),
            true: httpLink(transport),
            false: httpBatchLink(transport),
        }),
    ],
});

export const systemStatusQuery = {
    queryKey: ["system", "status"] as const,
    /**
     * Fetch the passive system status for the dashboard query cache.
     * @returns The current system status response.
     */
    queryFn: () => api.system.status.query(),
    staleTime: 30_000,
    ...queryRefresh("slow"),
    retry: 1,
};
