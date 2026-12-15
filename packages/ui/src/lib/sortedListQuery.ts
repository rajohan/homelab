import type { TableCursor, TableSort } from "@homelab/contracts/tableSort";
import type { UseInfiniteQueryResult } from "@tanstack/react-query";

/**
 * Keep a paged table mounted while the server applies a different ordering.
 * @param scope - Resource and filter values identifying the list, excluding its ordering.
 * @param sort - Requested server ordering, or null for the default.
 * @returns Query options that reuse rows only within the same filtered list.
 */
export function sortedListQuery<Cursor extends TableCursor | string = TableCursor>(
    scope: readonly (string | boolean | undefined)[],
    sort: TableSort | null
) {
    return {
        queryKey: [...scope, sort],
        initialPageParam: undefined as NoInfer<Cursor> | undefined,
        getNextPageParam: (page: { nextCursor: NoInfer<Cursor> | null }) =>
            page.nextCursor ?? undefined,
        placeholderData: <T>(
            data: T,
            previous: { queryKey: readonly unknown[] } | undefined
        ) =>
            previous?.queryKey.length === scope.length + 1 &&
            scope.every((value, index) => value === previous.queryKey[index])
                ? data
                : undefined,
    };
}

/**
 * Pause automatic continuation during refresh and sort changes.
 * @param query - Server-paged results with their current loading state.
 * @param loadingLabel - Accessible feedback while older rows are requested.
 * @param errors - Use "next" when the initial read and refresh have a separate notice.
 * @returns Scroll controls that retry the specific read that failed.
 */
export function listContinuation(
    query: UseInfiniteQueryResult,
    loadingLabel: string,
    errors: "all" | "next" = "all"
) {
    const restart = query.isError && !query.isFetchNextPageError;
    return {
        hasMore: query.hasNextPage && !restart,
        loading: query.isFetchingNextPage,
        refreshing: query.isRefetching || query.isPlaceholderData,
        error:
            query.isFetchNextPageError || (restart && errors === "all")
                ? query.error
                : undefined,
        loadingLabel,
        onLoadMore: () =>
            void (restart
                ? query.refetch({ cancelRefetch: false })
                : query.fetchNextPage({ cancelRefetch: false })),
    };
}
