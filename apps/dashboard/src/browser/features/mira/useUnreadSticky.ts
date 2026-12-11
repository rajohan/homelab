import type { MiraConversationSummary } from "@homelab/contracts/mira";
import { type InfiniteData, useQueryClient } from "@tanstack/react-query";
import { useState, useSyncExternalStore } from "react";

import { type api, dashboardErrorStatus } from "../../api/client";

type Page = Awaited<ReturnType<typeof api.mira.conversations.list.query>>;
type Transcript = Awaited<ReturnType<typeof api.mira.conversations.read.query>>;

/** The conversation the Unread view keeps while the operator reads it, shown as read. */
export interface StickyConversation {
    readonly row: MiraConversationSummary;
    /** The search whose results it was opened from, which alone list it among results. */
    readonly search: string | undefined;
}

/** The conversation being kept: its id, the row it was opened from, if any, and the
 * search whose results that row was in. */
interface Held {
    readonly id: string;
    readonly row?: MiraConversationSummary;
    readonly search?: string | undefined;
}

/**
 * The newest copy of a conversation in the lists already loaded, the All view's included.
 * @param pages - The loaded pages of every conversation list.
 * @param id - The conversation.
 * @returns Its row with the highest version, if any list has it.
 */
function listed(
    pages: readonly (readonly [unknown, InfiniteData<Page> | undefined])[],
    id: string
): MiraConversationSummary | undefined {
    let found: MiraConversationSummary | undefined;
    for (const [, data] of pages)
        for (const page of data?.pages ?? [])
            for (const row of page.rows)
                if (
                    row.id === id &&
                    (!found ||
                        row.version > found.version ||
                        (row.version === found.version &&
                            row.updatedAt > found.updatedAt))
                )
                    found = row;
    return found;
}

/**
 * A database timestamp as an ISO 8601 one, as the conversation lists give it: a
 * conversation's own read gives the database's text form, such as
 * `2026-12-10 14:05:09.123456+00`.
 * @param value - The timestamp.
 * @returns Such as `2026-12-10T14:05:09.123456+00:00`.
 */
function iso(value: string): string {
    return value.replace(" ", "T").replace(/([+-]\d{2})$/, "$1:00");
}

/**
 * Keep the conversation the operator opens from the Unread view in it, shown as read,
 * so it does not leave the list while they read it. It is the conversation they opened
 * last from the view or selected since the view was chosen, not the one that was open
 * when they chose it. It goes when they choose All, open another conversation or reload
 * the page.
 * @param options - What the list shows.
 * @param options.active - Whether the list shows only unread conversations.
 * @param options.selected - The open conversation.
 * @returns The kept conversation, with a reliable row once one is known, and `opened`,
 * for a row to tell that the operator opened it, with the search whose results listed it.
 */
export function useUnreadSticky({
    active,
    selected,
}: {
    readonly active: boolean;
    readonly selected: string | undefined;
}) {
    const client = useQueryClient();
    const [held, setHeld] = useState<Held>();
    const [seen, setSeen] = useState({ active, selected });
    if (seen.active !== active || seen.selected !== selected) {
        setSeen({ active, selected });
        if (!active) setHeld(undefined);
        // Choosing the view keeps nothing: the open conversation is already read, and
        // listing it there reads as an unread one that will not go away. Opening one by
        // other means, such as a link or a new chat, keeps that one.
        else if (seen.active !== active) setHeld(undefined);
        else if (selected && selected !== held?.id) setHeld({ id: selected });
    }
    // Watch the cached copies without a query of its own, which would replace the chat's
    // options for its conversation's query.
    const cache = client.getQueryCache();
    const subscribe = (notify: () => void) => cache.subscribe(notify);
    const inList = useSyncExternalStore(subscribe, () =>
        held
            ? listed(
                  client.getQueriesData<InfiniteData<Page>>({
                      queryKey: ["operations", "mira", "conversations", "group"],
                  }),
                  held.id
              )
            : undefined
    );
    // The open conversation's own read is the freshest copy while its chat polls it.
    const read = useSyncExternalStore(subscribe, () =>
        held
            ? client.getQueryData<Transcript>([
                  "operations",
                  "mira",
                  "conversation",
                  held.id,
              ])?.conversation
            : undefined
    );

    // A read that finds the conversation gone, such as one deleted in another tab, ends
    // the hold: the cached copies would otherwise keep listing it.
    const gone = useSyncExternalStore(
        subscribe,
        () =>
            Boolean(held) &&
            dashboardErrorStatus(
                client.getQueryState(["operations", "mira", "conversation", held?.id])
                    ?.error
            ) === 404
    );

    let sticky: StickyConversation | undefined;
    if (held && !gone) {
        const known = inList ?? held.row;
        const fresh = read && {
            id: read.id,
            title: read.title,
            version: read.version,
            channelId: read.channelId,
            agentId: read.agentId,
            archivedAt: read.archivedAt,
            createdAt: iso(read.createdAt),
            updatedAt: iso(read.updatedAt),
            unread: read.unread,
        };
        const row =
            fresh && known && Number.isNaN(Date.parse(fresh.updatedAt))
                ? { ...fresh, createdAt: known.createdAt, updatedAt: known.updatedAt }
                : (fresh ?? known);
        // Archived conversations are never unread, and the view does not list them.
        if (row && !row.archivedAt)
            sticky = { row: { ...row, unread: 0 }, search: held.search };
    }
    return {
        sticky,
        opened: (chat: MiraConversationSummary, search: string | undefined) => {
            if (active) setHeld({ id: chat.id, row: chat, search });
        },
    };
}
