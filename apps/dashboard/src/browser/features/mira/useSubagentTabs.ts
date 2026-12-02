import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Page delegated threads while the Subagents pane is open.
 * @param id - Current conversation.
 * @param runId - Latest observed run.
 * @param active - Whether to check for newly delegated work.
 * @returns Agent labels and paging controls for the workspace tabs.
 */
export function useSubagentTabs(id: string, runId: string | undefined, active: boolean) {
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "subagent-tabs", id, runId, active],
        initialPageParam: undefined as string | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.subagents.query(
                { id, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        placeholderData: keepPreviousData,
        refetchInterval: active ? 1500 : false,
    });
    const agents = [
        ...new Map(
            (query.data?.pages.flatMap((page) => page.rows) ?? []).map((row) => [
                row.id,
                row,
            ])
        ).values(),
    ];
    return {
        agents,
        isPending: query.isPending,
        error: query.error,
        hasNextPage: query.hasNextPage,
        isFetching: query.isFetching,
        fetchNextPage: query.fetchNextPage,
        failedNextPage: query.isFetchNextPageError,
    };
}
