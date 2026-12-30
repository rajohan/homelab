import type { MiraConversationCursor } from "@homelab/contracts/mira";
import {
    EmptyState,
    InfiniteScrollTrigger,
    listContinuation,
    Notice,
    queryRefresh,
    readFailed,
    RetryNotice,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { ConversationRow } from "./ConversationRow";
import { useSidebar } from "./sidebarContext";
import type { StickyConversation } from "./useUnreadSticky";

/** Which conversations a list shows: a channel's threads, an agent's conversations
 * outside channels, Mira's own, the archive, or what a search finds; all of them, or
 * only those with unread messages. */
export type ConversationFilter = (
    | { readonly channel: string }
    | { readonly agent: string }
    | { readonly mira: true }
    | {
          readonly archived: true;
          readonly archiveSource: "manual" | "tasks";
          readonly search?: string;
      }
    | { readonly search: string }
) & { readonly unread?: true };

/**
 * Whether a list of unread conversations keeps the conversation the operator reads: a
 * channel's, an agent's or Mira's when it is there, and a search's when it was opened
 * from that search's results.
 * @param filter - What the list shows.
 * @param sticky - The conversation kept.
 * @returns Whether the list shows it.
 */
function keeps(filter: ConversationFilter, sticky: StickyConversation): boolean {
    const { row } = sticky;
    if (!filter.unread || "archived" in filter) return false;
    if ("channel" in filter) return row.channelId === filter.channel;
    if ("agent" in filter) return !row.channelId && row.agentId === filter.agent;
    if ("mira" in filter) return !row.channelId && !row.agentId;
    return sticky.search === filter.search;
}

/**
 * The conversations a filter selects, newest first, loading older ones as the list
 * scrolls to its end. A refresh fetches every loaded page again from the newest, so the
 * conversations already shown stay when a new one arrives. A list of unread
 * conversations also keeps the one the operator reads, in its place by last activity.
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
    const { sticky } = useSidebar();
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
    if (threads.data && sticky && !byId.has(sticky.row.id) && keeps(filter, sticky)) {
        const at = Date.parse(sticky.row.updatedAt);
        const after = rows.findIndex((chat) => Date.parse(chat.updatedAt) < at);
        rows.splice(after === -1 ? rows.length : after, 0, sticky.row);
    }
    return (
        <>
            {threads.isPending && !readFailed(threads) && (
                <p className="px-2.5 py-1 text-xs text-primary-400">Loading…</p>
            )}
            {threads.isSuccess && rows.length === 0 && (
                <EmptyState
                    className="rounded-lg p-2 text-xs leading-5"
                    message={filter.unread ? "No unread conversations." : empty}
                />
            )}
            {readFailed(threads) && !threads.isFetchNextPageError && (
                <RetryNotice query={threads}>
                    <Notice tone="danger">The conversations could not be loaded.</Notice>
                </RetryNotice>
            )}
            {rows.map((chat) => (
                <ConversationRow key={chat.id} chat={chat} place={place} />
            ))}
            {threads.data && (
                <InfiniteScrollTrigger
                    itemCount={rows.length}
                    {...listContinuation(
                        threads,
                        "Loading earlier conversations…",
                        "next"
                    )}
                />
            )}
        </>
    );
}
