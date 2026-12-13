import type { MiraAttachment } from "@homelab/contracts/mira";
import {
    ActionGroup,
    Button,
    ErrorNotice,
    FileDropZone,
    IconButton,
    LoadingState,
} from "@homelab/ui";
import { Paperclip, RotateCw, Trash2 } from "lucide-react";
import { type ReactNode, type Ref, useImperativeHandle, useRef, useState } from "react";

import { useOperation } from "../operations/useOperation";
import { AttachmentDialog } from "./AttachmentDialog";
import { AttachmentPreview } from "./AttachmentPreview";
import { AttachmentRow } from "./AttachmentRow";
import {
    attachmentSizeLabel,
    chatAttachmentAccept,
    fitsAttachmentLimit,
    messageFileLimit,
    uploadChatAttachment,
} from "./uploadChatAttachment";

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
    onChange,
    disabled = false,
    onBusyChange,
    onBrowse,
    compact = false,
    actions,
    controls,
    children,
    handle,
}: {
    /** Lets another part of the chat hand files to this picker. */
    readonly handle?: Ref<AttachmentPickerHandle> | undefined;
    readonly value: MiraAttachment[];
    readonly onChange: (files: MiraAttachment[]) => void;
    readonly disabled?: boolean;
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
    const uploading = useRef(false);
    const [open, setOpen] = useState(false);
    const [preview, setPreview] = useState<MiraAttachment>();
    const [remaining, setRemaining] = useState<{ file: File; id: string }[]>([]);
    const upload = useOperation(async (files: { file: File; id: string }[], signal) => {
        const accepted = [...value];
        onBusyChange?.(true);
        try {
            if (accepted.length + files.length > messageFileLimit)
                throw new Error(`Attach up to ${messageFileLimit} files per message.`);
            if (files.some(({ file }) => !fitsAttachmentLimit(file)))
                throw new Error(
                    `Each file must be between 1 byte and ${attachmentSizeLabel}.`
                );
            setRemaining(files);
            for (const [index, entry] of files.entries()) {
                const { file, id } = entry;
                accepted.push(await uploadChatAttachment(file, id, signal));
                onChange([...accepted]);
                setRemaining(files.slice(index + 1));
            }
        } finally {
            uploading.current = false;
            onBusyChange?.(false);
        }
    });
    const blocked =
        disabled ||
        upload.isPending ||
        remaining.length > 0 ||
        value.length >= messageFileLimit;
    const addFiles = (files: File[]) => {
        if (blocked || uploading.current || files.length === 0) return false;
        uploading.current = true;
        upload.mutate(files.map((file) => ({ file, id: crypto.randomUUID() })));
        return true;
    };
    useImperativeHandle(handle, () => ({ add: addFiles }));
    function remove(index: number) {
        const buttons = list.current?.querySelectorAll<HTMLButtonElement>(
            "[data-remove-attachment]"
        );
        const fallback = open ? choose.current : attach.current;
        (buttons?.[index + 1] ?? buttons?.[index - 1] ?? fallback)?.focus();
        onChange(value.filter((_, position) => position !== index));
    }
    const files = (
        <>
            {value.length > 0 && (
                <ul
                    ref={list}
                    className={
                        open
                            ? "max-h-[min(42dvh,24rem)] scroll-frame space-y-2 p-2"
                            : "grid max-h-36 scroll-frame grid-cols-1 gap-2 p-2 sm:grid-cols-2"
                    }
                >
                    {value.map((file, index) => (
                        <AttachmentRow
                            key={file.id}
                            file={file}
                            disabled={disabled || upload.isPending}
                            onPreview={() => setPreview(file)}
                            onRemove={() => remove(index)}
                        />
                    ))}
                </ul>
            )}
            {upload.isPending && (
                <LoadingState
                    label={
                        remaining[0]
                            ? `Uploading ${remaining[0].file.name} · ${remaining.length} remaining`
                            : "Preparing files…"
                    }
                />
            )}
            {upload.error && <ErrorNotice error={upload.error} />}
            {remaining.length > 0 && !upload.isPending && (
                <ActionGroup>
                    <Button
                        icon={Trash2}
                        variant="danger"
                        disabled={disabled}
                        onClick={() => {
                            setRemaining([]);
                            upload.reset();
                        }}
                    >
                        Discard failed uploads
                    </Button>
                    <Button
                        icon={RotateCw}
                        busy={upload.isPending}
                        variant="primary"
                        disabled={disabled}
                        onClick={() => {
                            if (uploading.current) return;
                            uploading.current = true;
                            upload.mutate(remaining);
                        }}
                    >
                        Retry upload
                    </Button>
                </ActionGroup>
            )}
        </>
    );
    return (
        <FileDropZone
            disabled={blocked}
            onFiles={addFiles}
            className="@container/attachment-picker flex min-w-0 flex-col gap-2"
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
                    addFiles(files);
                }}
                disabled={blocked}
            />
            <div
                className={
                    compact
                        ? "order-last flex min-w-0 flex-wrap items-center gap-0.5"
                        : "flex flex-col gap-2 min-[30rem]:flex-row"
                }
            >
                {compact ? (
                    <IconButton
                        ref={attach}
                        icon={Paperclip}
                        label="Attach files"
                        busy={upload.isPending}
                        disabled={blocked}
                        onClick={() => setOpen(true)}
                    />
                ) : (
                    <Button
                        ref={attach}
                        variant="secondary"
                        busy={upload.isPending}
                        disabled={blocked}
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
                                ? "ml-auto flex max-w-full flex-wrap items-center justify-end gap-1"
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
                    disabled={blocked}
                    count={value.length}
                    onFiles={addFiles}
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
