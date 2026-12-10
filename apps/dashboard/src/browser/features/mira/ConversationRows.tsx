import type { MiraConversationCursor } from "@homelab/contracts/mira";
import { InfiniteScrollTrigger, queryRefresh } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { ConversationRow } from "./ConversationRow";

/** Which conversations a list shows: a channel's threads, an agent's conversations
 * outside channels, Mira's own, the archive, or what a search finds; all of them, or
 * only those with unread messages. */
export type ConversationFilter = (
    | { readonly channel: string }
    | { readonly agent: string }
    | { readonly mira: true }
    | { readonly archived: true; readonly search?: string }
    | { readonly search: string }
) & { readonly unread?: true };

/**
 * The conversations a filter selects, newest first, loading older ones as the list
 * scrolls to its end. A refresh fetches every loaded page again from the newest, so the
 * conversations already shown stay when a new one arrives.
 * @returns The rows with their loading, empty, error and continuation states.
 */
export function ConversationRows({
    filter,
    place,
    empty = "No conversations yet.",
}: {
    readonly filter: ConversationFilter;
    /** Where the rows are listed, so the same conversation elsewhere is told apart. */
    readonly place: string;
    readonly empty?: string;
}) {
    const threads = useInfiniteQuery({
        queryKey: ["operations", "mira", "conversations", "group", filter],
        initialPageParam: undefined as MiraConversationCursor | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.conversations.list.query(
                { ...filter, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        ...queryRefresh("fast"),
    });
    // A conversation can move between pages while they are fetched again one after another.
    const loaded = threads.data?.pages.flatMap((page) => page.rows) ?? [];
    const byId = new Map<string, (typeof loaded)[number]>();
    for (const chat of loaded) if (!byId.has(chat.id)) byId.set(chat.id, chat);
    const rows = [...byId.values()];
    return (
        <>
            {threads.isPending && (
                <p className="px-2.5 py-1 text-xs text-primary-400">Loading…</p>
            )}
            {threads.data && rows.length === 0 && (
                <p className="px-2.5 py-1 text-xs text-primary-400">
                    {filter.unread ? "No unread conversations." : empty}
                </p>
            )}
            {threads.error && !threads.isFetchNextPageError && (
                <p className="px-2.5 py-1 text-xs text-red-300">
                    The conversations could not be loaded.
                </p>
            )}
            {rows.map((chat) => (
                <ConversationRow key={chat.id} chat={chat} place={place} />
            ))}
            {threads.data && (
                <InfiniteScrollTrigger
                    itemCount={rows.length}
                    hasMore={threads.hasNextPage}
                    loading={threads.isFetchingNextPage}
                    refreshing={threads.isRefetching}
                    error={threads.isFetchNextPageError ? threads.error : undefined}
                    onLoadMore={() => void threads.fetchNextPage()}
                />
            )}
        </>
    );
}
