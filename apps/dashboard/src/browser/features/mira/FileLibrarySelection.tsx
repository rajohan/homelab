import { httpOperations } from "@homelab/contracts/generated/http";
import { Button, IconButton } from "@homelab/ui";
import { Download, Paperclip, Trash2, X } from "lucide-react";

/**
 * Act on the files chosen in selection mode: download, delete or, in the composer's
 * picker, attach them. Shorten visible labels before separating the actions.
 * @returns A toolbar with the selection's size and its bulk actions.
 */
export function FileLibrarySelection({
    count,
    onDownload,
    onDelete,
    onAttach,
    room,
    onCancel,
}: {
    readonly count: number;
    readonly onDownload: () => void;
    readonly onDelete: () => void;
    /** Attach the selection to the message being written; only the picker offers it. */
    readonly onAttach?: (() => void) | undefined;
    /** How many more files the message can carry. */
    readonly room?: number | undefined;
    readonly onCancel: () => void;
}) {
    const tooMany = room !== undefined && count > room;
    const { maxItems } = httpOperations.attachmentDeleteMany;
    return (
        <div
            role="toolbar"
            aria-label="Selected files"
            className="@container/selection flex flex-wrap items-center gap-x-1 gap-y-2 rounded-lg border border-accent-400/40 bg-accent-900/30 p-2 sm:px-3"
        >
            <output className="flex min-w-0 items-center gap-1.5 text-sm text-primary-100 @max-[13.5rem]/selection:w-full @max-[13.5rem]/selection:justify-center">
                <span className="inline-flex min-w-6 justify-center rounded-md bg-accent-400/15 px-1.5 py-0.5 font-medium text-accent-300 tabular-nums">
                    {count}
                </span>
                <span className="@min-[13.5rem]/selection:@max-[20rem]/selection:sr-only">
                    {count === 1 ? "file selected" : "files selected"}
                </span>
            </output>
            <div className="ms-auto flex max-w-full min-w-0 flex-wrap items-center justify-center gap-1 @max-[13.5rem]/selection:mx-auto @min-[16rem]/selection:gap-1.5">
                {onAttach && (
                    <Button
                        icon={Paperclip}
                        size="sm"
                        className="px-2 @max-[17rem]/selection:size-11 @max-[17rem]/selection:p-0 sm:@max-[17rem]/selection:size-9"
                        title="Attach"
                        disabled={count === 0 || tooMany}
                        onClick={onAttach}
                    >
                        <span className="@max-[17rem]/selection:sr-only">Attach</span>
                    </Button>
                )}
                {/* A narrow library shows the shared icon buttons, a wider one names them. */}
                <IconButton
                    icon={Download}
                    label="Download"
                    size="sm"
                    variant="secondary"
                    className="sm:size-9 @min-[31rem]/selection:hidden"
                    disabled={count === 0}
                    onClick={onDownload}
                />
                <Button
                    icon={Download}
                    size="sm"
                    variant="secondary"
                    className="hidden @min-[31rem]/selection:inline-flex"
                    disabled={count === 0}
                    onClick={onDownload}
                >
                    Download
                </Button>
                <IconButton
                    icon={Trash2}
                    label="Delete"
                    size="sm"
                    variant="danger"
                    className="sm:size-9 @min-[31rem]/selection:hidden"
                    disabled={count === 0 || count > maxItems}
                    onClick={onDelete}
                />
                <Button
                    icon={Trash2}
                    size="sm"
                    variant="danger"
                    className="hidden @min-[31rem]/selection:inline-flex"
                    disabled={count === 0 || count > maxItems}
                    onClick={onDelete}
                >
                    Delete
                </Button>
                <IconButton
                    icon={X}
                    label="Stop selecting"
                    size="sm"
                    variant="ghost"
                    className="sm:size-9"
                    onClick={onCancel}
                />
            </div>
            {(tooMany || count > maxItems) && (
                <output className="w-full text-xs text-amber-300">
                    {tooMany && (
                        <span className="block">
                            {room === 0
                                ? "The message has no room for more files."
                                : `The message can carry ${room} more.`}
                        </span>
                    )}
                    {count > maxItems && (
                        <span className="block">{`Delete up to ${maxItems} files at a time.`}</span>
                    )}
                </output>
            )}
        </div>
    );
}
