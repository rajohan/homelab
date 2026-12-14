import {
    incidentSortColumns,
    jobSortColumns,
    snapshotSortColumns,
    updateSortColumns,
} from "@homelab/contracts/generated/tools";
import {
    type TableCursor,
    tablePage,
    type TableSort,
} from "@homelab/contracts/tableSort";
import type { UseInfiniteQueryResult } from "@tanstack/react-query";

export const incidentPage = tablePage(incidentSortColumns);
export const snapshotPage = tablePage(snapshotSortColumns);
export const jobPage = tablePage(jobSortColumns);
export const softwarePage = tablePage(updateSortColumns);

/**
 * Keep a paged table mounted while the server applies a different ordering.
 * @param scope - Resource and filter values identifying the list, excluding its ordering.
 * @param sort - Requested server ordering, or null for the default.
 * @returns Query options that reuse rows only within the same filtered list.
 */
export function sortedListQuery(
    scope: readonly (string | boolean | undefined)[],
    sort: TableSort | null
) {
    return {
        queryKey: [...scope, sort],
        initialPageParam: undefined as TableCursor | undefined,
        getNextPageParam: (page: { nextCursor: TableCursor | null }) =>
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
 * @returns Scroll controls that retry the specific read that failed.
 */
export function listContinuation(query: UseInfiniteQueryResult, loadingLabel: string) {
    return {
        hasMore: query.hasNextPage,
        loading: query.isFetchingNextPage,
        refreshing: query.isRefetching || query.isPlaceholderData,
        error: query.isError ? query.error : undefined,
        loadingLabel,
        onLoadMore: () =>
            void (query.isRefetchError ? query.refetch() : query.fetchNextPage()),
    };
}
