import type { MiraAttachment } from "@homelab/contracts/mira";
import { useLayoutEffect, useRef, useState } from "react";

import { useOperation } from "../operations/useOperation";
import {
    type AttachmentLimits,
    attachmentSizeLabel,
    fitsAttachmentLimit,
    uploadChatAttachment,
} from "./uploadChatAttachment";

export interface PendingUpload {
    readonly id: string;
    readonly file: File;
    readonly cancel: AbortController;
    readonly transfer?:
        | { readonly sent: number; readonly seconds?: number | undefined }
        | undefined;
    readonly error?: string | undefined;
}
type Batch = { files: PendingUpload[]; order: string[]; lifetime: AbortController };

function originalOrder<T extends { id: string }>(entries: T[], order: string[]) {
    return entries.toSorted((a, b) => order.indexOf(a.id) - order.indexOf(b.id));
}

/** Transfer one message's attachments in selection order. A rejected file can
 * be retried in place, even if a later file already reached the server.
 * @param props - Current confirmed draft, picker state and draft callbacks.
 * @returns Confirmed and pending rows, validation feedback and local actions.
 */
export function useAttachmentUploads({
    value,
    limits,
    disabled,
    onChange,
    onBusyChange,
}: {
    readonly value: MiraAttachment[];
    readonly limits: AttachmentLimits;
    readonly disabled: boolean;
    readonly onChange: (files: MiraAttachment[]) => void;
    readonly onBusyChange: ((busy: boolean) => void) | undefined;
}) {
    const [waiting, setWaiting] = useState<PendingUpload[]>([]);
    const [order, setOrder] = useState<string[]>([]);
    const [limit, setLimit] = useState("");
    const active = useRef<AbortController | null>(null);
    function update(id: string, changes: Partial<PendingUpload>) {
        setWaiting((current) =>
            current.map((item) => (item.id === id ? { ...item, ...changes } : item))
        );
    }
    function remove(id: string) {
        setLimit("");
        setWaiting((current) => current.filter((item) => item.id !== id));
    }
    const upload = useOperation(
        async (batch: Batch, session) => {
            const accepted = [...value];
            for (const item of batch.files) {
                const { id, file, cancel } = item;
                if (cancel.signal.aborted) continue;
                const signal = AbortSignal.any([
                    session,
                    batch.lifetime.signal,
                    cancel.signal,
                ]);
                const started = performance.now();
                update(id, { transfer: { sent: 0 }, error: undefined });
                try {
                    const fileData = await uploadChatAttachment(
                        file,
                        id,
                        signal,
                        (sent) => {
                            if (signal.aborted) return;
                            const seconds = (performance.now() - started) / 1000;
                            const left =
                                seconds >= 1 && sent > 0
                                    ? Math.ceil((seconds * (file.size - sent)) / sent)
                                    : undefined;
                            update(id, { transfer: { sent, seconds: left } });
                        }
                    );
                    signal.throwIfAborted();
                    accepted.push(fileData);
                    onChange(originalOrder(accepted, batch.order));
                    remove(id);
                } catch (error) {
                    // A dismissed item may already be absent. A session change
                    // invalidates the whole batch, including the remaining files.
                    if (batch.lifetime.signal.aborted) return;
                    if (session.aborted) throw error;
                    if (!cancel.signal.aborted)
                        update(id, {
                            error:
                                error instanceof Error
                                    ? error.message
                                    : "This file could not be uploaded.",
                            transfer: undefined,
                        });
                }
            }
        },
        undefined,
        () => active.current?.signal
    );
    const busy = upload.isPending;
    const unresolved = waiting.length > 0;
    const rows = unresolved ? originalOrder([...value, ...waiting], order) : value;
    const blocked = disabled || busy || rows.length >= limits.count;
    useLayoutEffect(
        () => () => {
            active.current?.abort();
            onBusyChange?.(false);
        },
        [onBusyChange]
    );
    useLayoutEffect(() => {
        // Never send a partially uploaded group without letting the operator
        // retry or remove every failed file.
        onBusyChange?.(busy || unresolved);
    }, [onBusyChange, busy, unresolved]);

    async function transfer(files: PendingUpload[], selected: string[]) {
        if (files.length === 0 || active.current || disabled) return;
        const lifetime = new AbortController();
        active.current = lifetime;
        try {
            await upload.mutateAsync({ files, order: selected, lifetime });
        } catch (error) {
            if (lifetime.signal.aborted) return;
            for (const item of files)
                update(item.id, {
                    error: error instanceof Error ? error.message : "Upload cancelled.",
                    transfer: undefined,
                });
        } finally {
            if (active.current === lifetime) active.current = null;
        }
    }
    function add(files: File[]) {
        if (blocked || active.current || files.length === 0) return false;
        if (files.length + rows.length > limits.count) {
            setLimit(
                `Attach up to ${limits.count} files per message. Choose fewer files.`
            );
            return false;
        }
        if (limits.totalBytes !== undefined) {
            const selected = rows.reduce(
                (sum, entry) => sum + ("cancel" in entry ? entry.file.size : entry.bytes),
                0
            );
            const adding = files.reduce((sum, file) => sum + file.size, 0);
            if (selected + adding > limits.totalBytes) {
                setLimit(
                    "Attachments must total no more than " +
                        limits.totalBytes / (1024 * 1024) +
                        " MiB."
                );
                return false;
            }
        }
        setLimit("");
        const items = files.map((file) => ({
            id: crypto.randomUUID(),
            file,
            cancel: new AbortController(),
            error: fitsAttachmentLimit(file)
                ? undefined
                : `Use a file between 1 byte and ${attachmentSizeLabel}.`,
        }));
        const selected = [...rows, ...items].map((item) => item.id);
        setOrder(selected);
        setWaiting([...waiting, ...items]);
        const valid = items.filter((item) => !item.error);
        void transfer(valid, selected);
        return valid.length > 0;
    }
    return {
        rows,
        busy,
        blocked,
        limit,
        unresolved,
        add,
        retry: (item: PendingUpload) => {
            void transfer([item], order);
        },
        remove: (entry: PendingUpload | MiraAttachment) => {
            if ("cancel" in entry) {
                entry.cancel.abort();
                remove(entry.id);
            } else if (!busy) {
                setLimit("");
                onChange(value.filter((file) => file.id !== entry.id));
            }
        },
    };
}
