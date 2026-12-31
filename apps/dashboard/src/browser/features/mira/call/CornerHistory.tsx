import type { MiraConversationCursor } from "@homelab/contracts/mira";
import {
    Button,
    EmptyState,
    ErrorNotice,
    InfiniteScrollTrigger,
    listContinuation,
    QueryStatus,
    useClock,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Check, Plus, Search } from "lucide-react";
import { useDeferredValue, useState } from "react";

import { api } from "../../../api/client";
import { useOperation } from "../../operations/useOperation";
import { conversationTime } from "../conversationTime";
import { unreadCount } from "../unreadCount";

/** Switch active threads in place, using the same cursor and unread counts as full chat.
 * @returns A searchable history and an explicit action to start a new thread.
 */
export function CornerHistory({
    selected,
    select,
}: {
    readonly selected: string | null;
    readonly select: (id: string) => void;
}) {
    const [term, setTerm] = useState("");
    const search = useDeferredValue(term.trim());
    const now = useClock("minute");
    const list = useInfiniteQuery({
        queryKey: ["operations", "mira", "conversations", "group", { search }],
        initialPageParam: undefined as MiraConversationCursor | undefined,
        queryFn: ({ pageParam, signal }) =>
            api.mira.conversations.list.query(
                { search, ...(pageParam ? { before: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
    });
    const [id] = useState(() => crypto.randomUUID());
    const start = useOperation(async (_: undefined, signal) => {
        const chat = await api.mira.conversations.create.mutate(
            { id, title: "New conversation" },
            { signal }
        );
        select(chat.id);
    });
    const chats = [
        ...new Map(
            list.data?.pages.flatMap((page) =>
                page.rows.map((row) => [row.id, row] as const)
            )
        ).values(),
    ];
    return (
        <div className="flex min-h-0 grow flex-col">
            <div className="space-y-2 p-3">
                <Button
                    variant="secondary"
                    fullWidth
                    icon={Plus}
                    onClick={() => start.mutate(undefined)}
                    busy={start.isPending}
                >
                    New chat
                </Button>
                {start.error && <ErrorNotice error={start.error} />}
                <label className="flex items-center gap-2 rounded-xl bg-primary-950 px-3 ring-1 ring-primary-700 focus-within:ring-accent-400">
                    <Search
                        className="size-4 shrink-0 text-primary-400"
                        aria-hidden="true"
                    />
                    <input
                        type="search"
                        value={term}
                        onChange={(event) => setTerm(event.target.value)}
                        placeholder="Search chats"
                        aria-label="Search chats"
                        maxLength={160}
                        className="h-11 min-w-0 grow bg-transparent text-base outline-none sm:text-sm"
                    />
                </label>
            </div>
            <div className="min-h-0 flex-1 overflow-y-auto overscroll-contain border-t border-primary-700">
                {!list.data && <QueryStatus query={list} label="Loading chats…" />}
                {list.data && chats.length === 0 && (
                    <div className="p-3">
                        <EmptyState
                            message={
                                search ? "No matching chats." : "No conversations yet."
                            }
                        />
                    </div>
                )}
                {chats.map((chat) => (
                    <button
                        type="button"
                        key={chat.id}
                        aria-current={selected === chat.id || undefined}
                        className="flex min-h-12 w-full cursor-pointer items-center gap-2 border-b border-primary-800 px-4 py-2 text-left text-sm hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-current:bg-accent-400/10 aria-current:text-accent-200"
                        disabled={start.isPending}
                        onClick={() => select(chat.id)}
                    >
                        <span className="min-w-0 flex-1 truncate">{chat.title}</span>
                        {chat.unread > 0 && (
                            <span className="font-semibold text-accent-300">
                                {unreadCount(chat.unread)}
                            </span>
                        )}
                        <time
                            dateTime={chat.updatedAt}
                            className="text-xs text-primary-400"
                        >
                            {conversationTime(chat.updatedAt, now)}
                        </time>
                        {selected === chat.id && <Check aria-hidden="true" size={16} />}
                    </button>
                ))}
                {list.data && (
                    <InfiniteScrollTrigger
                        itemCount={chats.length}
                        {...listContinuation(
                            list,
                            "Loading earlier conversations…",
                            "next"
                        )}
                    />
                )}
            </div>
        </div>
    );
}
