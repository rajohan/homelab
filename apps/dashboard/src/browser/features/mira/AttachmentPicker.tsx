import type { MiraAttachment } from "@homelab/contracts/mira";
import { Button, FileDropZone, IconButton, Notice } from "@homelab/ui";
import { Paperclip } from "lucide-react";
import {
    type ReactNode,
    type Ref,
    useImperativeHandle,
    useLayoutEffect,
    useRef,
    useState,
} from "react";

import { AttachmentDialog } from "./AttachmentDialog";
import { AttachmentPreview } from "./AttachmentPreview";
import { AttachmentRow } from "./AttachmentRow";
import { PendingUploadRow } from "./PendingUploadRow";
import {
    type AttachmentLimits,
    chatAttachmentAccept,
    chatLimits,
} from "./uploadChatAttachment";
import { useAttachmentUploads } from "./useAttachmentUploads";

export interface AttachmentPickerHandle {
    /** Upload files as dropped ones are. False when the picker takes none now. */
    readonly add: (files: File[]) => boolean;
}

/**
 * Upload selected files independently, preserving accepted attachments if another upload fails.
 * @returns Shared attachment controls with explicit file and count limits.
 */
export function AttachmentPicker({
    value,
    limits = chatLimits,
    onChange,
    disabled = false,
    onBusyChange,
    onBrowse,
    preventAdd = false,
    compact = false,
    actions,
    controls,
    children,
    handle,
}: {
    /** Lets another part of the chat hand files to this picker. */
    readonly handle?: Ref<AttachmentPickerHandle> | undefined;
    readonly value: MiraAttachment[];
    readonly limits?: AttachmentLimits;
    readonly onChange: (files: MiraAttachment[]) => void;
    readonly disabled?: boolean;
    /** A step note takes only text. Existing attachments can still be removed. */
    readonly preventAdd?: boolean;
    readonly compact?: boolean;
    readonly actions?: ReactNode;
    readonly controls?: ReactNode;
    readonly children?: ReactNode;
    readonly onBrowse?: () => void;
    readonly onBusyChange?: (busy: boolean) => void;
}) {
    const input = useRef<HTMLInputElement>(null);
    const list = useRef<HTMLUListElement>(null);
    const attach = useRef<HTMLButtonElement>(null);
    const choose = useRef<HTMLButtonElement>(null);
    const retryRow = useRef<HTMLElement | null>(null);
    const [open, setOpen] = useState(false);
    const [preview, setPreview] = useState<MiraAttachment>();

    const upload = useAttachmentUploads({
        limits,
        value,
        disabled: disabled || preventAdd,
        onChange,
        onBusyChange,
    });
    const { rows, blocked, busy } = upload;
    useImperativeHandle(handle, () => ({ add: upload.add }));
    // Keep focus on the file through the change from Retry to Preview.
    // Moving to another control during transfer cancels focus restoration.
    useLayoutEffect(() => {
        if (busy) return;
        const row = retryRow.current;
        retryRow.current = null;
        if (row && document.activeElement === row)
            row.querySelector<HTMLButtonElement>("button:enabled")?.focus({
                preventScroll: true,
            });
    }, [busy]);
    function remove(index: number) {
        const entry = rows[index];
        if (!entry) return;
        const next =
            list.current?.children[index + 1] ?? list.current?.children[index - 1];
        upload.remove(entry);
        requestAnimationFrame(() => {
            const fallback = open ? choose.current : attach.current;
            const target = next?.isConnected
                ? (next.querySelector<HTMLButtonElement>(
                      "[data-remove-attachment]:enabled"
                  ) ?? next.querySelector<HTMLButtonElement>("button:enabled"))
                : undefined;
            const button = target ?? fallback;
            button?.focus({ preventScroll: true });
            button?.scrollIntoView({ block: "nearest" });
        });
    }
    const summarize =
        compact &&
        rows.length > 0 &&
        !disabled &&
        !preventAdd &&
        !busy &&
        !upload.unresolved &&
        !upload.limit;
    const files = (
        <>
            {rows.length > 0 && (
                <ul
                    ref={list}
                    aria-label="Selected attachments"
                    className={
                        open
                            ? "grid min-w-0 gap-2"
                            : "chat-input-files grid max-h-36 scroll-frame grid-cols-1 gap-2 p-1 @min-[34rem]/attachment-picker:grid-cols-2"
                    }
                >
                    {rows.map((item, index) => (
                        <li
                            key={item.id}
                            tabIndex={-1}
                            className={
                                "flex min-w-0 items-center gap-1 rounded-lg border bg-surface-card p-1 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400 " +
                                ("cancel" in item && item.error
                                    ? "border-red-400/35"
                                    : "border-primary-700")
                            }
                        >
                            {"cancel" in item ? (
                                <PendingUploadRow
                                    item={item}
                                    onRemove={() => remove(index)}
                                    onRetry={
                                        disabled || preventAdd || busy
                                            ? undefined
                                            : () => {
                                                  const row =
                                                      list.current?.children[index];
                                                  if (row instanceof HTMLElement) {
                                                      retryRow.current = row;
                                                      row.focus({ preventScroll: true });
                                                  }
                                                  upload.retry(item);
                                              }
                                    }
                                />
                            ) : (
                                <AttachmentRow
                                    file={item}
                                    disabled={disabled || busy}
                                    onPreview={() => setPreview(item)}
                                    onRemove={() => remove(index)}
                                />
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {upload.limit && <Notice tone="warning">{upload.limit}</Notice>}
            {upload.unresolved && !busy && !upload.limit && (
                <output className="block px-2 text-xs wrap-anywhere text-primary-300">
                    Retry or remove failed files before sending.
                </output>
            )}
        </>
    );
    return (
        <FileDropZone
            paste
            disabled={blocked}
            onFiles={upload.add}
            className={
                "@container/attachment-picker flex min-w-0 flex-col gap-2" +
                (compact ? " chat-input-strip" : "") +
                (summarize ? " chat-files-ready" : "")
            }
        >
            {children}
            <input
                ref={input}
                type="file"
                multiple
                accept={chatAttachmentAccept}
                className="hidden"
                aria-label="Choose local attachments"
                onChange={(event) => {
                    const files = [...(event.target.files ?? [])];
                    event.target.value = "";
                    upload.add(files);
                }}
                disabled={blocked}
            />
            <div
                className={
                    compact
                        ? "chat-input-tools order-last flex min-w-0 flex-wrap items-center gap-1"
                        : "flex flex-col gap-2 min-[30rem]:flex-row"
                }
            >
                {compact ? (
                    <span className="relative inline-flex">
                        <IconButton
                            ref={attach}
                            icon={Paperclip}
                            label="Attach files"
                            aria-description={
                                rows.length > 0
                                    ? `${rows.length} selected. Open to review or remove files.`
                                    : undefined
                            }
                            busy={busy}
                            disabled={disabled || preventAdd}
                            onClick={() => setOpen(true)}
                        />
                        {summarize && (
                            <span
                                aria-hidden="true"
                                className="chat-file-count pointer-events-none absolute inset-e-0 top-0 hidden size-4 place-items-center rounded-full bg-accent-600 text-[0.625rem] font-semibold text-white ring-2 ring-primary-800"
                            >
                                {rows.length}
                            </span>
                        )}
                    </span>
                ) : (
                    <Button
                        ref={attach}
                        variant="secondary"
                        busy={busy}
                        disabled={disabled || preventAdd}
                        onClick={() => setOpen(true)}
                    >
                        <Paperclip size={16} aria-hidden="true" />
                        Attach files
                    </Button>
                )}
                {controls}
                {actions && (
                    <div
                        className={
                            compact
                                ? "chat-send-tools ml-auto flex max-w-full flex-wrap items-center justify-end gap-1"
                                : "ml-auto flex shrink-0 items-center gap-2"
                        }
                    >
                        {actions}
                    </div>
                )}
            </div>
            {!open && !preview && files}
            {open && !preview && (
                <AttachmentDialog
                    limits={limits}
                    disabled={blocked}
                    count={rows.length}
                    browseDisabled={upload.unresolved}
                    onFiles={upload.add}
                    chooseRef={choose}
                    onChoose={() => input.current?.click()}
                    onBrowse={
                        onBrowse
                            ? () => {
                                  setOpen(false);
                                  onBrowse();
                              }
                            : undefined
                    }
                    onClose={() => setOpen(false)}
                >
                    {files}
                </AttachmentDialog>
            )}
            {preview && (
                <AttachmentPreview file={preview} onClose={() => setPreview(undefined)} />
            )}
        </FileDropZone>
    );
}
