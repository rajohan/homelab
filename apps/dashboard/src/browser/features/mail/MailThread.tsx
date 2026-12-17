import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    Card,
    EmptyState,
    formatDateTime,
    Inspector,
    Notice,
    QueryStatus,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { ChevronUp, Mail, Paperclip, Reply } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { MailComposer } from "./MailComposer";

export type Letter = ToolContracts["mira_mail_thread"]["output"]["messages"][number];

/** Open a thread beside the list. Remote markup stays inert, including links and image tags.
 * @returns Chronological messages and a reply control only for an eligible current message.
 */
export function MailThread({
    inboxId,
    threadId,
    title,
    onClose,
}: {
    readonly inboxId: string;
    readonly threadId: string;
    readonly title: string;
    readonly onClose: () => void;
}) {
    const [reply, setReply] = useState<Letter>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mail-thread", inboxId, threadId],
        gcTime: 0,
        retry: false,
        initialPageParam: undefined as string | undefined,
        queryFn: ({ signal, pageParam }) =>
            api.mira.mail.thread.query(
                { inboxId, threadId, cursor: pageParam },
                { signal }
            ),
        getNextPageParam: (page, _pages, _last, params) =>
            page.nextCursor && !params.includes(page.nextCursor)
                ? page.nextCursor
                : undefined,
        refetchInterval: (state) =>
            state.state.error || reply || (state.state.data?.pages.length ?? 0) > 1
                ? false
                : 30_000,
    });
    const pages = query.data?.pages ?? [];
    const latest = pages[0]?.messages.find((m) => m.canReply);
    const messages = [
        ...new Map(
            pages
                .toReversed()
                .flatMap((page) => page.messages.map((m) => [m.messageId, m] as const))
        ).values(),
    ];
    return (
        <Inspector
            title={title}
            icon={Mail}
            compactTitle="Conversation"
            returnTo="Mail"
            onClose={onClose}
        >
            <QueryStatus query={query} label="Opening conversation…" />
            {query.isSuccess && (
                <div className="space-y-3">
                    {query.hasNextPage && (
                        <Button
                            icon={ChevronUp}
                            variant="secondary"
                            busy={query.isFetchingNextPage}
                            onClick={() => void query.fetchNextPage()}
                        >
                            Earlier messages
                        </Button>
                    )}
                    {messages.length === 0 && (
                        <EmptyState message="No readable messages in this part of the conversation." />
                    )}
                    {messages.map((m) => (
                        <Card
                            key={m.messageId}
                            className="space-y-3 text-sm wrap-anywhere"
                        >
                            <header className="space-y-1 border-b border-primary-700 pb-3">
                                <div className="flex flex-wrap items-baseline justify-between gap-x-3 gap-y-1">
                                    <bdi className="min-w-0 font-semibold">{m.from}</bdi>
                                    <time
                                        className="text-xs text-primary-400"
                                        dateTime={m.timestamp}
                                    >
                                        {formatDateTime(m.timestamp)}
                                    </time>
                                </div>
                                {m.to.length > 0 && (
                                    <p className="text-primary-300">
                                        To <bdi>{m.to.join(", ")}</bdi>
                                    </p>
                                )}
                                {m.cc.length > 0 && (
                                    <p className="text-primary-300">
                                        Cc <bdi>{m.cc.join(", ")}</bdi>
                                    </p>
                                )}
                                {m.replyTo.length > 0 && (
                                    <p className="text-primary-300">
                                        Reply to <bdi>{m.replyTo.join(", ")}</bdi>
                                    </p>
                                )}
                            </header>
                            {m.htmlSource && (
                                <Notice tone="neutral">
                                    Only HTML is available. Showing the original source.
                                </Notice>
                            )}
                            <div
                                dir="auto"
                                className="leading-relaxed whitespace-pre-wrap"
                            >
                                {m.content || "No message text."}
                            </div>
                            {m.truncated && (
                                <Notice tone="warning">
                                    This message exceeds the display limit. Only the first
                                    part is shown.
                                </Notice>
                            )}
                            {m.attachments.length > 0 && (
                                <ul className="space-y-1 border-t border-primary-700 pt-3">
                                    {m.attachments.map((a) => (
                                        <li
                                            key={a.id}
                                            className="flex items-start gap-2 text-primary-300"
                                        >
                                            <Paperclip
                                                className="mt-0.5 shrink-0"
                                                size={15}
                                                aria-hidden="true"
                                            />
                                            <bdi>{a.name}</bdi>
                                            <span className="ml-auto shrink-0 text-xs">
                                                {Math.ceil(a.bytes / 1024)} KB
                                            </span>
                                        </li>
                                    ))}
                                </ul>
                            )}
                            {latest?.messageId === m.messageId && (
                                <div className="flex justify-end">
                                    <Button
                                        size="sm"
                                        icon={Reply}
                                        onClick={() => setReply(m)}
                                    >
                                        Reply
                                    </Button>
                                </div>
                            )}
                        </Card>
                    ))}
                </div>
            )}
            {reply && (
                <MailComposer
                    inboxId={inboxId}
                    reply={reply}
                    onClose={() => setReply(undefined)}
                />
            )}
        </Inspector>
    );
}
