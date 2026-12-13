import type {
    MiraChatFileCursor,
    MiraChatFileEntry,
} from "@homelab/contracts/miraChatChanges";
import { fileTypeIcon, ScrollList } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { FileDiff, Files } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { AttachmentPreview } from "./AttachmentPreview";
import { ChatActivityDisclosure } from "./ChatActivityDisclosure";
import { chatActivityMaxHeight } from "./chatActivityStyles";
import { ChatFileRow } from "./ChatFileRow";

/** Show confirmed workspace edits and files returned or shared in this conversation.
 * @returns A compact disclosure with owned file previews and downloads when the artifact is available.
 */
export function ChatChanges({
    conversationId,
    active,
}: {
    readonly conversationId: string;
    readonly active: boolean;
}) {
    const [selected, setSelected] = useState<MiraChatFileEntry>();
    const [expanded, setExpanded] = useState(false);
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
    if (entries.length === 0 && !query.error) return null;
    return (
        <div className="min-w-0 overflow-hidden rounded-lg border border-primary-700 bg-surface-heading">
            <ChatActivityDisclosure
                label="Files and changes"
                icon={Files}
                summaryFormat="path"
                summary={entries[0]?.change?.path ?? entries[0]?.file?.name ?? ""}
                onOpenChange={setExpanded}
            >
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
                            onPreview={setSelected}
                        />
                    )}
                    className={`${chatActivityMaxHeight} rounded-none border-x-0 border-t border-b-0 border-primary-700 bg-surface-card`}
                    itemClassName="flex min-w-0 items-center gap-1 border-t-0 px-2.5"
                    continuation={{
                        hasMore: expanded && query.hasNextPage,
                        loading: query.isFetchingNextPage,
                        refreshing: query.isFetching && !query.isFetchingNextPage,
                        error: query.error ?? undefined,
                        onLoadMore: () =>
                            void (query.isError && !query.isFetchNextPageError
                                ? query.refetch()
                                : query.fetchNextPage()),
                        loadingLabel: "Loading earlier files…",
                    }}
                />
            </ChatActivityDisclosure>
            {selected?.file && (
                <AttachmentPreview
                    file={selected.file}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </div>
    );
}
