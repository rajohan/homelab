import { httpOperations } from "@homelab/contracts/generated/http";
import { attachmentUpload } from "@homelab/contracts/generated/httpValidators";

export const chatAttachmentAccept =
    "image/png,image/jpeg,image/gif,image/webp,application/pdf,text/plain,text/csv,application/json,.txt,.json,.csv,.md,.svg,.yaml,.yml,.ts,.tsx,.js,.py,.sh,.log";

/** Store a selected local file using the dashboard's authenticated chat file endpoint.
 * @param file - File selected by the operator.
 * @param id - Stable upload identity reused if a request must be verified again.
 * @param signal - Cancels an upload when the UI or account session closes.
 * @returns The owned file metadata after the file has passed server validation.
 */
export async function uploadChatAttachment(file: File, id: string, signal: AbortSignal) {
    const route = httpOperations.attachmentUpload;
    if (file.size === 0 || file.size > route.maxBytes)
        throw new Error("Each file must be between 1 byte and 25 MiB.");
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
