import type {
    MiraChatFileCursor,
    MiraChatFileEntry,
} from "@homelab/contracts/miraChatChanges";
import { Button, CompactFilePath, ErrorNotice, fileTypeIcon } from "@homelab/ui";
import { useInfiniteQuery } from "@tanstack/react-query";
import { Download, FileDiff, Files, FileWarning } from "lucide-react";
import { useState } from "react";

import { api } from "../../api/client";
import { AttachmentPreview } from "./AttachmentPreview";
import { ChatActivityDisclosure } from "./ChatActivityDisclosure";

const changeLabels = { added: "Added", modified: "Modified", deleted: "Deleted" };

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
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "chat-files", conversationId],
        initialPageParam: null as MiraChatFileCursor | null,
        queryFn: ({ pageParam, signal }) =>
            api.mira.chatFiles.query(
                { id: conversationId, ...(pageParam && { before: pageParam }) },
                { signal }
            ),
        getNextPageParam: (page) => page.nextCursor ?? undefined,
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
            >
                <div className="max-h-[min(18rem,40dvh)] overflow-y-auto border-t border-primary-700 bg-surface-card">
                    <ul className="divide-y divide-primary-700">
                        {entries.map((entry) => {
                            const { file, change } = entry;
                            const TitleIcon = change
                                ? FileDiff
                                : fileTypeIcon({ name: file?.name ?? "" });
                            const name = change?.path ?? file?.name ?? "Unavailable file";
                            const fileLabel =
                                entry.kind === "check" ? "Job output" : "Attachment";
                            const operation = change
                                ? changeLabels[change.operation]
                                : fileLabel;
                            const body = (
                                <>
                                    <TitleIcon
                                        size={15}
                                        aria-hidden="true"
                                        className="shrink-0 text-primary-400"
                                    />
                                    <CompactFilePath
                                        path={name}
                                        detail={operation}
                                        className="font-medium text-primary-100"
                                    />
                                    {change && !file && (
                                        <span
                                            title="Diff unavailable"
                                            className="shrink-0 text-primary-400"
                                        >
                                            <FileWarning
                                                size={14}
                                                aria-label="Diff unavailable"
                                            />
                                        </span>
                                    )}
                                    {change &&
                                        change.additions !== null &&
                                        change.deletions !== null && (
                                            <span className="ml-auto shrink-0 font-mono text-xs whitespace-nowrap tabular-nums">
                                                <span className="text-emerald-300">
                                                    +{change.additions}
                                                </span>{" "}
                                                <span className="text-red-300">
                                                    −{change.deletions}
                                                </span>
                                            </span>
                                        )}
                                </>
                            );
                            return (
                                <li
                                    key={entry.id}
                                    className="flex min-w-0 items-center gap-1 px-2 py-1"
                                >
                                    {file ? (
                                        <button
                                            type="button"
                                            aria-label={`View ${name}`}
                                            onClick={() => setSelected(entry)}
                                            className="flex min-w-0 flex-1 cursor-pointer items-center gap-2 rounded-md px-1.5 py-1 text-left text-sm hover:bg-primary-700/50"
                                        >
                                            {body}
                                        </button>
                                    ) : (
                                        <div className="flex min-w-0 flex-1 items-center gap-2 px-1.5 py-1 text-sm">
                                            {body}
                                        </div>
                                    )}
                                    {file && !change && (
                                        <a
                                            href={`/api/mira/files/${file.id}`}
                                            download={file.name}
                                            aria-label={`Download ${file.name}`}
                                            className="inline-flex size-9 shrink-0 items-center justify-center rounded-md text-primary-300 hover:bg-primary-700/50 hover:text-primary-100"
                                        >
                                            <Download size={15} aria-hidden="true" />
                                        </a>
                                    )}
                                </li>
                            );
                        })}
                    </ul>
                    {query.error && <ErrorNotice error={query.error} />}
                    {query.hasNextPage && (
                        <Button
                            variant="ghost"
                            size="sm"
                            className="m-1"
                            busy={query.isFetchingNextPage}
                            onClick={() => void query.fetchNextPage()}
                        >
                            Earlier files
                        </Button>
                    )}
                </div>
            </ChatActivityDisclosure>
            {selected?.file && (
                <AttachmentPreview
                    file={selected.file}
                    changePreview={Boolean(selected.change)}
                    onClose={() => setSelected(undefined)}
                />
            )}
        </div>
    );
}
