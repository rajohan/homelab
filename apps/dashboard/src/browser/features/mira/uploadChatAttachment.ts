import {
    codeFileExtensions,
    documentExtensions,
    recordingTypes,
} from "@homelab/contracts/files";
import { httpOperations } from "@homelab/contracts/generated/http";
import { attachmentUpload } from "@homelab/contracts/generated/httpValidators";

const route = httpOperations.attachmentUpload;
export const messageFileLimit = route.maxPerMessage;
export interface AttachmentLimits {
    readonly count: number;
    readonly totalBytes?: number;
}

export const chatLimits: AttachmentLimits = { count: messageFileLimit };
export const mailLimits = { count: route.maxPerEmail, totalBytes: route.maxEmailBytes };

export const attachmentSizeLabel = `${route.maxBytes / (1024 * 1024)} MiB`;

/** Validate the size before uploading this file.
 * @param file - Local attachment for a message or browser upload.
 * @returns Whether the file fits the server's upload range.
 */
export function fitsAttachmentLimit(file: File): boolean {
    return file.size > 0 && file.size <= route.maxBytes;
}

export const chatAttachmentAccept = [
    "image/png,image/jpeg,image/gif,image/webp,application/pdf",
    ...documentExtensions,
    ...[...recordingTypes.values()].flat(),
    "text/plain,text/csv,application/json,.txt,.log,.csv,.tsv,.json,.jsonl,.ndjson,.md,.mdown,.markdown",
    ...codeFileExtensions,
].join(",");

/** Store one file through the authenticated attachment route. Browser progress
 * is sent bytes only. The server must still confirm the exact attachment.
 * @param file - File chosen by the operator.
 * @param id - Stable upload identity for an explicit retry.
 * @param signal - Aborted when cancelled or the session closes.
 * @param onProgress - Optional byte counter for the transfer to the dashboard.
 * @returns The owned attachment, after identity, name and size verification.
 */
export async function uploadChatAttachment(
    file: File,
    id: string,
    signal: AbortSignal,
    onProgress?: (bytes: number) => void
) {
    signal.throwIfAborted();
    if (!fitsAttachmentLimit(file))
        throw new Error(`Each file must be between 1 byte and ${attachmentSizeLabel}.`);
    const attachment: unknown = await new Promise<unknown>((resolve, reject) => {
        const request = new XMLHttpRequest();
        request.open(route.method, route.path);
        request.responseType = "json";
        request.setRequestHeader(route.idHeader, id);
        request.setRequestHeader(route.nameHeader, encodeURIComponent(file.name));
        request.setRequestHeader("Content-Type", route.requestMediaType);
        const abort = () => request.abort();
        const fail = () => reject(new Error(uploadError(request.status)));
        request.addEventListener("error", fail);
        request.addEventListener("timeout", fail);
        request.addEventListener("abort", () =>
            reject(new DOMException("Upload cancelled.", "AbortError"))
        );
        request.addEventListener("load", () => {
            if (request.status === route.responseStatus) resolve(request.response);
            else fail();
        });
        request.addEventListener("loadend", () =>
            signal.removeEventListener("abort", abort)
        );
        if (onProgress)
            request.upload.addEventListener("progress", (event) =>
                onProgress(Math.min(event.loaded, file.size))
            );
        signal.addEventListener("abort", abort, { once: true });
        try {
            request.send(file);
        } catch {
            signal.removeEventListener("abort", abort);
            fail();
        }
    });
    signal.throwIfAborted();
    if (
        !attachmentUpload.checkOutput(attachment) ||
        attachment.id !== id ||
        attachment.name !== file.name ||
        attachment.bytes !== file.size
    )
        throw new Error("The uploaded file could not be verified.");
    return attachment;
}

function uploadError(status: number) {
    if (status === 401 || status === 403) return "Sign in again to upload this file.";
    if (status === 409) return "This file changed. Choose it again.";
    if (status === 412 || status === 429) return "Upload limit reached. Try again later.";
    if (status === 413) return "File exceeds " + attachmentSizeLabel + ".";
    if (status === 400 || status === 415 || status === 422)
        return "Choose a supported image, document, audio, video or UTF-8 text file.";
    return "Upload failed. Check your connection and try again.";
}
