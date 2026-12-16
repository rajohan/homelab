import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    Button,
    Card,
    EmptyState,
    Inspector,
    listContinuation,
    Notice,
    QueryStatus,
    ScrollList,
    Timestamp,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Mail, Paperclip, Reply } from "lucide-react";
import { useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { MailActions, type MailControls } from "./MailActions";
import { MailComposer } from "./MailComposer";
import type { MailRowData } from "./MailRow";

export type Letter = ToolContracts["mira_mail_thread"]["output"]["messages"][number];

/** Open a thread beside the list. Remote markup stays inert, including links and image tags.
 * @returns Newest messages first and a reply control only for an eligible current message.
 */
export function MailThread({
    inboxId,
    selected,
    controls,
    onClose,
}: {
    readonly inboxId: string;
    readonly selected: MailRowData;
    readonly controls: MailControls | undefined;
    readonly onClose: () => void;
}) {
    const { threadId } = selected;
    const trashMessageId = selected.trashed ? selected.messageId : null;
    const [reply, setReply] = useState<Letter>();
    const query = useInfiniteQuery({
        queryKey: ["operations", "mail", "thread", inboxId, threadId, trashMessageId],
        gcTime: 0,
        retry: false,
        initialPageParam: undefined as string | undefined,
        queryFn: ({ signal, pageParam }) =>
            api.mira.mail.thread.query(
                { inboxId, threadId, trashMessageId, cursor: pageParam },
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
    const seen = new Set<string>();
    const messages = pages
        .flatMap((page) => page.messages.toReversed())
        .filter((m) => {
            if (seen.has(m.messageId)) return false;
            seen.add(m.messageId);
            return true;
        });
    const locked = requiresStepUp(query.error);
    return (
        <Inspector
            title={selected.subject || "(No subject)"}
            triggerId={"mail-" + selected.messageId}
            icon={Mail}
            compactTitle="Conversation"
            returnTo="Mail"
            onClose={onClose}
        >
            {(!query.isFetchNextPageError || locked) && (
                <QueryStatus query={query} label="Opening conversation…" />
            )}
            {query.isSuccess && !query.hasNextPage && messages.length === 0 && (
                <EmptyState message="No readable messages in this conversation." />
            )}
            {!locked && (query.isSuccess || query.isFetchNextPageError) && (
                <ScrollList
                    label="Conversation messages"
                    rows={messages}
                    getKey={(m) => m.messageId}
                    continuation={listContinuation(
                        query,
                        "Loading earlier messages…",
                        "next"
                    )}
                    renderItem={(m) => (
                        <Card className="space-y-3 text-sm wrap-anywhere">
                            <header className="space-y-1 border-b border-primary-700 pb-3">
                                <div className="flex items-start justify-between gap-2">
                                    <div className="min-w-0 space-y-1">
                                        <bdi className="block font-semibold">
                                            {m.from}
                                        </bdi>
                                        <Timestamp
                                            className="text-xs text-primary-400"
                                            value={m.timestamp}
                                        />
                                    </div>
                                    {controls && (
                                        <MailActions message={m} controls={controls} />
                                    )}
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
                    )}
                />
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
