import type { MiraConversationCursor } from "@homelab/contracts/mira";
import {
    buttonStyles,
    DropdownMenu,
    type DropdownMenuAction,
    InfiniteScrollTrigger,
    queryRefresh,
} from "@homelab/ui";
import { useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight, type LucideIcon, SquarePen } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { ConversationLink } from "./ConversationLink";

/** What a group's threads are: a channel's, an agent's outside channels, or a folder's. */
export type ThreadFilter =
    | { readonly channel: string }
    | { readonly agent: string }
    | { readonly folder: string };

/** A channel, agent or folder that opens to show its conversations, loading older ones
 * as the list scrolls to its end.
 * @returns A toggle with optional new-thread and action controls, and the threads once open.
 */
export function ThreadGroup({
    label,
    icon: Icon,
    filter,
    start,
    actions,
    selected,
    onSelect,
}: {
    readonly label: string;
    readonly icon: LucideIcon;
    readonly filter: ThreadFilter;
    /** Where a new thread in this group starts, when the group has its own threads. */
    readonly start?: { readonly channel: string } | { readonly agent: string };
    readonly actions?: readonly DropdownMenuAction[];
    readonly selected?: string | undefined;
    readonly onSelect?: (() => void) | undefined;
}) {
    const [open, setOpen] = useState(false);
    const [older, setOlder] = useState(false);
    const threads = useQuery({
        queryKey: ["operations", "mira", "conversations", "group", filter],
        queryFn: ({ signal }) =>
            api.mira.conversations.list.query({ ...filter, archived: false }, { signal }),
        enabled: open,
        ...queryRefresh("fast"),
    });
    const history = useInfiniteQuery({
        queryKey: [
            "operations",
            "mira",
            "conversations",
            "group",
            filter,
            "history",
            threads.data?.nextCursor,
        ],
        initialPageParam: threads.data?.nextCursor as MiraConversationCursor | undefined,
        enabled: open && older && !!threads.data?.nextCursor,
        queryFn: ({ pageParam, signal }) =>
            api.mira.conversations.list.query(
                {
                    ...filter,
                    archived: false,
                    ...(pageParam ? { before: pageParam } : {}),
                },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        staleTime: Infinity,
        refetchOnWindowFocus: false,
        refetchOnReconnect: false,
    });
    const loaded = [
        ...(threads.data?.rows ?? []),
        ...(history.data?.pages.flatMap((page) => page.rows) ?? []),
    ];
    const byId = new Map<string, (typeof loaded)[number]>();
    for (const chat of loaded) if (!byId.has(chat.id)) byId.set(chat.id, chat);
    const rows = [...byId.values()];
    const hasMore = history.data ? history.hasNextPage : !!threads.data?.nextCursor;
    return (
        <div>
            <div className="flex items-center gap-0.5">
                <button
                    type="button"
                    aria-expanded={open}
                    onClick={() => setOpen(!open)}
                    className="flex min-h-9 min-w-0 flex-1 items-center gap-1.5 rounded-lg px-1.5 text-sm text-primary-200 transition-colors hover:bg-primary-800 hover:text-primary-50"
                >
                    {open ? (
                        <ChevronDown size={14} aria-hidden="true" className="shrink-0" />
                    ) : (
                        <ChevronRight size={14} aria-hidden="true" className="shrink-0" />
                    )}
                    <Icon
                        size={14}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400"
                    />
                    <span className="truncate font-medium">{label}</span>
                </button>
                {start && (
                    <Link
                        to="/mira"
                        search={start}
                        onClick={onSelect}
                        aria-label={`New thread in ${label}`}
                        title={`New thread in ${label}`}
                        className={buttonStyles({ variant: "ghost", size: "sm" })}
                    >
                        <SquarePen size={14} aria-hidden="true" />
                    </Link>
                )}
                {actions && actions.length > 0 && (
                    <DropdownMenu label={`Actions for ${label}`} actions={actions} />
                )}
            </div>
            {open && (
                <div className="mt-0.5 ml-3 space-y-0.5 border-l border-primary-700 pl-1.5">
                    {threads.isPending && (
                        <p className="px-2.5 py-1 text-xs text-primary-400">Loading…</p>
                    )}
                    {threads.data && rows.length === 0 && (
                        <p className="px-2.5 py-1 text-xs text-primary-400">
                            No conversations yet.
                        </p>
                    )}
                    {threads.error && (
                        <p className="px-2.5 py-1 text-xs text-red-300">
                            The conversations could not be loaded.
                        </p>
                    )}
                    {rows.map((chat) => (
                        <ConversationLink
                            key={chat.id}
                            chat={chat}
                            selected={selected}
                            onSelect={onSelect}
                            compact
                        />
                    ))}
                    {threads.data && (
                        <InfiniteScrollTrigger
                            itemCount={rows.length}
                            hasMore={hasMore}
                            loading={history.isFetching}
                            refreshing={threads.isFetching}
                            error={history.error ?? undefined}
                            onLoadMore={() => {
                                if (history.isError) void history.refetch();
                                else {
                                    setOlder(true);
                                    if (history.data) void history.fetchNextPage();
                                }
                            }}
                        />
                    )}
                </div>
            )}
        </div>
    );
}
