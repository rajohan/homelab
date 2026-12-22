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
import { AttachmentRow } from "./AttachmentRow";
import { PendingUploadRow } from "./PendingUploadRow";
import {
    type AttachmentLimits,
    chatAttachmentAccept,
    chatLimits,
} from "./uploadChatAttachment";
import { useAttachmentUploads } from "./useAttachmentUploads";
import { useAttachmentViewer } from "./useAttachmentViewer";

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
    const regularTools =
        actions && !controls
            ? "grid min-w-0 grid-cols-1 gap-2 @min-[17rem]/attachment-picker:flex @min-[17rem]/attachment-picker:justify-between"
            : "flex min-w-0 flex-wrap items-center justify-between gap-2";
    const input = useRef<HTMLInputElement>(null);
    const list = useRef<HTMLUListElement>(null);
    const attach = useRef<HTMLButtonElement>(null);
    const choose = useRef<HTMLButtonElement>(null);
    const retryRow = useRef<HTMLElement | null>(null);
    const [open, setOpen] = useState(false);
    const { open: showFile, preview } = useAttachmentViewer("message");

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
                        "grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-2" +
                        (open ? "" : " chat-input-files max-h-36 scroll-frame p-1")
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
                                    onPreview={() => showFile(item, value)}
                                    onRemove={() => remove(index)}
                                />
                            )}
                        </li>
                    ))}
                </ul>
            )}
            {upload.limit && <Notice tone="warning">{upload.limit}</Notice>}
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
            {compact && children}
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
                        : regularTools
                }
            >
                {!compact && controls}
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
                        icon={Paperclip}
                        size="sm"
                        variant="secondary"
                        busy={busy}
                        disabled={disabled || preventAdd}
                        onClick={() => setOpen(true)}
                    >
                        Attach files
                    </Button>
                )}
                {compact && controls}
                {compact && actions ? (
                    <div className="chat-send-tools ml-auto flex max-w-full flex-wrap items-center justify-end gap-1">
                        {actions}
                    </div>
                ) : (
                    actions
                )}
            </div>
            {!compact && children}
            {!open && files}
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
            {preview}
        </FileDropZone>
    );
}
