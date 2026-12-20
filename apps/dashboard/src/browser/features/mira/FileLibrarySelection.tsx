import { httpOperations } from "@homelab/contracts/generated/http";
import { Button, IconButton } from "@homelab/ui";
import { Download, Paperclip, Trash2, X } from "lucide-react";

/**
 * Act on the files chosen in selection mode: download, delete or, in the composer's
 * picker, attach them. Keep actions together below the count on narrow screens.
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
            className="@container/selection flex flex-wrap items-center gap-2 rounded-lg border border-accent-400/40 bg-accent-900/30 p-2 sm:px-3"
        >
            <p
                className="min-w-0 flex-[1_1_7rem] text-sm text-primary-100"
                aria-live="polite"
            >
                {count === 1 ? "1 file selected" : `${count} files selected`}
                {tooMany && (
                    <span className="block text-xs text-primary-400">
                        {room === 0
                            ? "The message has no room for more files."
                            : `The message can carry ${room} more.`}
                    </span>
                )}
                {count > maxItems && (
                    <span className="block text-xs text-primary-400">
                        {`Delete up to ${maxItems} files at a time.`}
                    </span>
                )}
            </p>
            <div className="ml-auto flex max-w-full flex-wrap items-center justify-end gap-1.5">
                {onAttach && (
                    <Button
                        icon={Paperclip}
                        size="sm"
                        className="px-2 @max-[14.5rem]/selection:size-11 @max-[14.5rem]/selection:p-0"
                        title="Attach"
                        disabled={count === 0 || tooMany}
                        onClick={onAttach}
                    >
                        <span className="@max-[14.5rem]/selection:sr-only">Attach</span>
                    </Button>
                )}
                {/* A narrow library shows the shared icon buttons, a wider one names them. */}
                <IconButton
                    icon={Download}
                    label="Download"
                    size="sm"
                    variant="secondary"
                    className="sm:size-9 @lg/library:hidden"
                    disabled={count === 0}
                    onClick={onDownload}
                />
                <Button
                    icon={Download}
                    size="sm"
                    variant="secondary"
                    className="hidden @lg/library:inline-flex"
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
                    className="sm:size-9 @lg/library:hidden"
                    disabled={count === 0 || count > maxItems}
                    onClick={onDelete}
                />
                <Button
                    icon={Trash2}
                    size="sm"
                    variant="danger"
                    className="hidden @lg/library:inline-flex"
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
        </div>
    );
}
