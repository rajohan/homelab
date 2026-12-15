import type { LogCursor } from "@homelab/contracts/logs";
import { queryRefresh, readFailed } from "@homelab/ui";
import { hashKey, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useState } from "react";

interface LogPage<Entry> {
    entries: Entry[];
    nextCursor: LogCursor;
}

/**
 * Poll only the newest page. Keep the displayed records and their cursor together
 * while the operator is reading, even if an entire page of new records arrives.
 * @param enabled - Whether the source is available and the view is visible.
 * @param key - Source and filters for this log stream.
 * @param read - Fetch one page using the server cursor and cancellation signal.
 * @returns Refresh errors for the toolbar and older-page errors for the end of the list.
 */
export function useLogFeed<Entry extends { id: string }>(
    enabled: boolean,
    key: readonly unknown[],
    read: (cursor: LogCursor, signal: AbortSignal) => Promise<LogPage<Entry>>
) {
    const [live, setLive] = useState(true);
    const [reading, setReading] = useState<{ stream: string; page: LogPage<Entry> }>();
    const stream = hashKey(key);
    if (reading && reading.stream !== stream) setReading(undefined);
    const latest = useQuery({
        enabled,
        queryKey: key,
        queryFn: ({ signal }) => read(undefined, signal),
        ...(live
            ? queryRefresh("fast")
            : {
                  staleTime: Infinity,
                  refetchOnWindowFocus: false,
                  refetchOnReconnect: false,
              }),
        retry: false,
        gcTime: 0,
    });
    const page = reading?.page ?? latest.data;
    const cursor = page?.nextCursor;
    // The older pages are requested only by the end of the list. A different
    // cursor starts a fresh history without re-fetching the old pages.
    const history = useInfiniteQuery({
        enabled: false,
        queryKey: [...key, "older", cursor],
        initialPageParam: cursor,
        queryFn: ({ pageParam, signal }) => read(pageParam, signal),
        getNextPageParam: (result) => result.nextCursor ?? undefined,
        retry: false,
        gcTime: 0,
    });
    const newest = latest.data?.entries[0];
    const failed = readFailed(latest);
    return {
        live,
        changeLive: (follow: boolean) => {
            setLive(follow);
            if (follow) void latest.refetch({ cancelRefetch: false });
        },
        reading: !!reading,
        newRecords: !!newest && !page?.entries.some((entry) => entry.id === newest.id),
        setReadingPosition: (awayFromTop: boolean) => {
            if (awayFromTop && !reading && page) setReading({ stream, page });
            if (!awayFromTop && reading) setReading(undefined);
        },
        rows: history.data
            ? [
                  ...(page?.entries ?? []),
                  ...history.data.pages.flatMap((part) => part.entries),
              ]
            : (page?.entries ?? []),
        pending: latest.isPending && !failed,
        updatedAt: latest.dataUpdatedAt,
        failure: failed ? latest : null,
        continuation: {
            hasMore: !!cursor && (!history.data || history.hasNextPage),
            loading: history.isFetching,
            refreshing: !reading && latest.isRefetching,
            error: history.error ?? undefined,
            loadingLabel: "Loading older logs…",
            onLoadMore: () => {
                void history.fetchNextPage({ cancelRefetch: false });
            },
        },
    };
}
