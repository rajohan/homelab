import type { MiraChatFileCursor } from "@homelab/contracts/miraChatChanges";
import {
    EmptyState,
    fileTypeIcon,
    listContinuation,
    QueryStatus,
    ScrollList,
} from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { FileDiff, Files } from "lucide-react";

import { api } from "../../api/client";
import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import { chatActivityMaxHeight } from "./chatActivityStyles";
import { ChatFileRow } from "./ChatFileRow";
import type { WorkPanels } from "./ChatWork";
import { useAttachmentViewer } from "./useAttachmentViewer";

/** Show confirmed workspace edits and files returned or shared in this conversation.
 * @returns A compact disclosure with owned file previews and downloads when the artifact is available.
 */
export function ChatChanges({
    conversationId,
    active,
    panels,
}: {
    readonly conversationId: string;
    readonly active: boolean;
    readonly panels: WorkPanels;
}) {
    const viewer = useAttachmentViewer("chat");
    const expanded = panels.panel === "files";
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "chat-files", conversationId, expanded],
        initialPageParam: null as MiraChatFileCursor | null,
        queryFn: ({ pageParam, signal }) =>
            api.mira.chatFiles.query(
                { id: conversationId, ...(pageParam && { before: pageParam }) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
        // The closed summary polls only the first page, even after browsing older files.
        placeholderData: (previous, previousQuery) =>
            previousQuery?.queryKey[3] === conversationId ? previous : undefined,
        refetchInterval: active ? 5000 : 30_000,
    });
    const entries = [
        ...new Map(
            query.data?.pages.flatMap((page) => page.rows).map((row) => [row.id, row])
        ).values(),
    ];
    if (!expanded && entries.length === 0 && !query.error) return null;
    return (
        <>
            <ChatActivityDisclosure
                label="Files"
                icon={Files}
                open={expanded}
                warning={!!query.error}
                summary={entries[0]?.change?.path ?? entries[0]?.file?.name ?? ""}
                onToggle={(button) => panels.toggle("files", button)}
            >
                {!query.isFetchNextPageError && (
                    <div className="p-3 empty:hidden">
                        <QueryStatus query={query} label="Loading files…" />
                    </div>
                )}
                {query.isSuccess && entries.length === 0 && (
                    <EmptyState message="No files or changes." />
                )}
                {entries.length > 0 && (
                    <ScrollList
                        label="Files and changes"
                        bounded
                        framed
                        rows={entries}
                        getKey={(entry) => entry.id}
                        renderItem={(entry) => (
                            <ChatFileRow
                                entry={entry}
                                icon={
                                    entry.change
                                        ? FileDiff
                                        : fileTypeIcon(entry.file ?? { name: "" })
                                }
                                onPreview={({ file }) => {
                                    if (file)
                                        viewer.open(
                                            file,
                                            entries.flatMap((item) =>
                                                item.file ? [item.file] : []
                                            )
                                        );
                                }}
                            />
                        )}
                        className={`${chatActivityMaxHeight} rounded-none border-x-0 border-t border-b-0 border-primary-700 bg-surface-card`}
                        itemClassName="flex min-w-0 items-center gap-1 border-t-0 px-2.5"
                        continuation={listContinuation(
                            query,
                            "Loading earlier files…",
                            "next"
                        )}
                    />
                )}
            </ChatActivityDisclosure>
            {viewer.preview}
        </>
    );
}
