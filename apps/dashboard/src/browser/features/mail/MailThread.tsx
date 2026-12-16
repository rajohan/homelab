import { httpOperations } from "@homelab/contracts/generated/http";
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
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Mail, Reply } from "lucide-react";
import { useState } from "react";

import { api, requiresStepUp } from "../../api/client";
import { AttachmentFileActions } from "../mira/AttachmentFileActions";
import type { ReadableFile } from "../mira/attachmentUrl";
import { useAttachmentViewer } from "../mira/useAttachmentViewer";
import type { MailControls } from "./MailActions";
import { MailBody } from "./MailBody";
import { MailComposer } from "./MailComposer";
import { MailHeader } from "./MailHeader";
import type { MailRowData } from "./MailRow";

export type Letter = ToolContracts["mira_mail_thread"]["output"]["messages"][number];

function withinLimit(file: ReadableFile) {
    return file.bytes > 0 && file.bytes <= httpOperations.mailAttachment.maxBytes;
}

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
                        const available = files.filter((file) => withinLimit(file));
                        return (
                            <Card className="@container/mail-item space-y-3 text-sm wrap-anywhere">
                                <MailHeader message={m} controls={controls} />
                                <MailBody text={m.content} html={m.html} />
                                {m.truncated && (
                                    <Notice tone="warning">
                                        This message exceeds the display limit. Only the
                                        first part is shown.
                                    </Notice>
                                )}
                                {files.length > 0 && (
                                    <ul className="divide-y divide-primary-700 border-t border-primary-700 pt-2">
                                        {files.map((a) => (
                                            <li key={a.id} className="py-1">
                                                {withinLimit(a) ? (
                                                    <AttachmentFileActions
                                                        file={a}
                                                        onPreview={() =>
                                                            viewer.open(a, available)
                                                        }
                                                    />
                                                ) : (
                                                    <Notice tone="neutral">
                                                        <bdi>{a.name}</bdi>{" "}
                                                        {a.bytes
                                                            ? "exceeds the 25 MiB limit."
                                                            : "is empty."}
                                                    </Notice>
                                                )}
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
