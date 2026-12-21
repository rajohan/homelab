import type { ToolContracts } from "@homelab/contracts/generated/tools";
import {
    EmptyState,
    Inspector,
    listContinuation,
    QueryStatus,
    ScrollList,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Mail } from "lucide-react";
import { useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { AttachmentList } from "../mira/AttachmentList";
import type { ReadableFile } from "../mira/attachmentUrl";
import { useAttachmentViewer } from "../mira/useAttachmentViewer";
import type { MailControls } from "./MailActions";
import { MailComposer } from "./MailComposer";
import { MailMessage } from "./MailMessage";
import type { MailRowData } from "./MailRow";

export type Letter = ToolContracts["mira_mail_thread"]["output"]["messages"][number];

/** Open a thread beside the list. Only passive formatting and explicit external links survive.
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
    const viewer = useAttachmentViewer("message");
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
            state.state.error ||
            reply ||
            viewer.preview ||
            (state.state.data?.pages.length ?? 0) > 1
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
            compactTitle={null}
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
                    renderItem={(m) => {
                        const files: ReadableFile[] = m.attachments.map((a) => ({
                            id: a.id,
                            name: a.name,
                            bytes: a.bytes,
                            mediaType:
                                a.declaredMediaType
                                    ?.split(";")[0]
                                    ?.trim()
                                    .toLowerCase() || "application/octet-stream",
                            mail: { inboxId, messageId: m.messageId },
                        }));
                        return (
                            <MailMessage
                                message={m}
                                controls={controls}
                                onReply={
                                    latest?.messageId === m.messageId
                                        ? () => setReply(m)
                                        : undefined
                                }
                            >
                                {files.length > 0 && (
                                    <AttachmentList
                                        layout="mail"
                                        files={files}
                                        onOpen={viewer.open}
                                    />
                                )}
                            </MailMessage>
                        );
                    }}
                />
            )}
            {!locked && viewer.preview}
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
