import { Button, FileDropZone, FileFan, Modal } from "@homelab/ui";
import { Check, Files, FolderOpen, Paperclip } from "lucide-react";
import type { ReactNode, Ref } from "react";

import { type AttachmentLimits, attachmentSizeLabel } from "./uploadChatAttachment";

/**
 * Present local uploads and previously stored files in a scrollable attachment chooser.
 * @returns A shared web/Windows dialog with file dropping, selection and upload feedback.
 */
export function AttachmentDialog({
    disabled,
    limits,
    count,
    children,
    onFiles,
    onChoose,
    chooseRef,
    onBrowse,
    browseDisabled = false,
    onClose,
}: {
    readonly disabled: boolean;
    readonly count: number;
    readonly limits: AttachmentLimits;
    readonly children: ReactNode;
    readonly onFiles: (files: File[]) => void;
    readonly chooseRef: Ref<HTMLButtonElement>;
    readonly onChoose: () => void;
    readonly browseDisabled?: boolean;
    readonly onBrowse?: (() => void) | undefined;
    readonly onClose: () => void;
}) {
    return (
        <Modal
            title="Attach files"
            size="lg"
            icon={Paperclip}
            onClose={onClose}
            footer={
                <div className="flex flex-wrap items-center justify-between gap-2">
                    <span className="text-xs text-primary-300 tabular-nums">
                        {count} / {limits.count} selected
                    </span>
                    <Button icon={Check} onClick={onClose}>
                        Done
                    </Button>
                </div>
            }
        >
            <FileDropZone disabled={disabled} onFiles={onFiles} className="grid gap-3">
                {(dragging) => (
                    <>
                        {count >= limits.count ? (
                            <p className="text-sm text-primary-300">
                                Remove a file to add another.
                            </p>
                        ) : (
                            <div
                                data-dragging={dragging || undefined}
                                className={
                                    "group/drop flex min-w-0 flex-col items-center rounded-xl border border-dashed text-center focus-within:border-accent-400 motion-safe:transition-colors " +
                                    (count > 0 ? "gap-2 p-3 " : "gap-3 px-3 py-5 ") +
                                    (dragging
                                        ? "border-accent-400 bg-accent-400/10 ring-4 ring-accent-400/10 ring-inset"
                                        : "border-primary-600 bg-surface-heading hover:border-accent-400/70")
                                }
                            >
                                {!count && (
                                    <div className="[@media(max-height:32rem)]:hidden">
                                        <FileFan />
                                    </div>
                                )}
                                <div className="space-y-1">
                                    <p
                                        className={
                                            "text-sm font-medium " +
                                            (dragging
                                                ? "text-accent-200"
                                                : "text-primary-100")
                                        }
                                    >
                                        {dragging
                                            ? "Drop files to attach"
                                            : "Drop files here"}
                                    </p>
                                    <p className="text-xs leading-5 text-primary-400">
                                        Images, documents or code ·{" "}
                                        {limits.totalBytes
                                            ? limits.totalBytes / (1024 * 1024) +
                                              " MiB total"
                                            : attachmentSizeLabel + " each"}
                                    </p>
                                </div>
                                <div className="flex w-full flex-wrap justify-center gap-2">
                                    <Button
                                        ref={chooseRef}
                                        icon={FolderOpen}
                                        variant="secondary"
                                        disabled={disabled}
                                        onClick={onChoose}
                                        className="max-sm:grow"
                                    >
                                        Choose files
                                    </Button>
                                    {onBrowse && (
                                        <Button
                                            icon={Files}
                                            variant="secondary"
                                            disabled={disabled || browseDisabled}
                                            onClick={onBrowse}
                                            className="max-sm:grow"
                                        >
                                            Choose existing
                                        </Button>
                                    )}
                                </div>
                            </div>
                        )}
                        {children}
                    </>
                )}
            </FileDropZone>
        </Modal>
    );
}
