import type { LogCursor } from "@homelab/contracts/logs";
import { queryRefresh } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { useState } from "react";

interface LogPage<Entry> {
    entries: Entry[];
    nextCursor: LogCursor;
}

/**
 * Follow the newest log page until the operator reads older records.
 * @param enabled - Whether the source is available and the view is visible.
 * @param key - Source and filters for this log stream.
 * @param read - Fetch one page using the server cursor and cancellation signal.
 * @returns Refresh errors for the toolbar and older-page errors for the end of the list.
 */
export function useLogFeed<Entry>(
    enabled: boolean,
    key: readonly unknown[],
    read: (cursor: LogCursor, signal: AbortSignal) => Promise<LogPage<Entry>>
) {
    const [live, setLive] = useState(true);
    const [generation, setGeneration] = useState(0);
    const query = useInfiniteQuery({
        enabled,
        queryKey: [...key, generation],
        initialPageParam: undefined as LogCursor,
        queryFn: ({ pageParam, signal }) => read(pageParam, signal),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        ...(live
            ? queryRefresh("fast")
            : { refetchOnWindowFocus: false, refetchOnReconnect: false }),
        retry: false,
        // Never resume polling a previous visit's expanded history.
        gcTime: 0,
    });
    const readFailed = query.isError && !query.isFetchNextPageError;
    return {
        live,
        changeLive: (enabled: boolean) => {
            setLive(enabled);
            if (enabled) setGeneration((value) => value + 1);
        },
        rows: query.data?.pages.flatMap((page) => page.entries) ?? [],
        pending: query.isPending,
        updatedAt: query.dataUpdatedAt,
        failure: readFailed
            ? {
                  error: query.error,
                  busy: query.isFetching,
                  retry: () => void query.refetch({ cancelRefetch: false }),
              }
            : null,
        continuation: {
            hasMore: !readFailed && query.hasNextPage,
            loading: query.isFetchingNextPage,
            refreshing: query.isRefetching,
            error: query.isFetchNextPageError ? query.error : undefined,
            loadingLabel: "Loading older logs…",
            onLoadMore: () => {
                setLive(false);
                void query.fetchNextPage({ cancelRefetch: false });
            },
        },
    };
}
