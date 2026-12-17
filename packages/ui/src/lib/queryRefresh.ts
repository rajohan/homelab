import type { UseQueryResult } from "@tanstack/react-query";

const intervals = {
    progress: 1000,
    fast: 5000,
    normal: 15_000,
    slow: 30_000,
    history: 60_000,
} as const;

/**
 * Share foreground polling and immediate resume behavior across live query views.
 * @param cadence - The freshness budget appropriate to the source and cost of this query.
 * @returns TanStack Query options; unmounted or hidden views do not poll.
 */
export function queryRefresh(cadence: keyof typeof intervals) {
    return {
        refetchInterval: intervals[cadence],
        refetchIntervalInBackground: false,
        refetchOnWindowFocus: "always" as const,
        refetchOnReconnect: "always" as const,
    };
}

/** Keep the same retry control mounted while a failed initial read is retried.
 * @param query - The current query state, including its last failure time.
 * @returns Whether to retain the failure notice until a successful response.
 */
export function readFailed(
    query: Pick<UseQueryResult, "isError" | "isPending" | "errorUpdatedAt">
) {
    return query.isError || (query.isPending && query.errorUpdatedAt > 0);
}
