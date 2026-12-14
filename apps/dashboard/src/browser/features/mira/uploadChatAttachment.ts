import { httpOperations } from "@homelab/contracts/generated/http";
import { attachmentUpload } from "@homelab/contracts/generated/httpValidators";

const route = httpOperations.attachmentUpload;
export const messageFileLimit = route.maxPerMessage;
export const attachmentSizeLabel = `${route.maxBytes / (1024 * 1024)} MiB`;

/** Check the whole selection before sending the first file.
 * @param file - Local attachment for a message or browser upload.
 * @returns Whether the file fits the server's upload range.
 */
export function fitsAttachmentLimit(file: File): boolean {
    return file.size > 0 && file.size <= route.maxBytes;
}

export const chatAttachmentAccept =
    "image/png,image/jpeg,image/gif,image/webp,application/pdf,text/plain,text/csv,application/json,.txt,.json,.csv,.md,.svg,.yaml,.yml,.ts,.tsx,.js,.py,.sh,.log";

/** Store a selected local file using the dashboard's authenticated chat file endpoint.
 * @param file - File selected by the operator.
 * @param id - Stable upload identity reused if a request must be verified again.
 * @param signal - Cancels an upload when the UI or account session closes.
 * @returns The owned file metadata after the file has passed server validation.
 */
export async function uploadChatAttachment(file: File, id: string, signal: AbortSignal) {
    if (!fitsAttachmentLimit(file))
        throw new Error(`Each file must be between 1 byte and ${attachmentSizeLabel}.`);
    const response = await fetch(route.path, {
        method: route.method,
        body: file,
        signal,
        headers: {
            [route.idHeader]: id,
            [route.nameHeader]: encodeURIComponent(file.name),
            "content-type": route.requestMediaType,
        },
    });
    if (!response.ok)
        throw new Error(
            "The file could not be uploaded. Use PNG, JPEG, GIF, WebP, PDF or UTF-8 text and check your connection."
        );
    const attachment: unknown = await response.json();
    if (
        !attachmentUpload.checkOutput(attachment) ||
        attachment.id !== id ||
        attachment.name !== file.name ||
        attachment.bytes !== file.size
    )
        throw new Error("The uploaded file could not be verified.");
    return attachment;
}
