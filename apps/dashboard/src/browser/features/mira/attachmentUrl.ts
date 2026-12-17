import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import type { MiraAttachment } from "@homelab/contracts/mira";

export type ReadableFile = Pick<MiraAttachment, "id" | "name" | "mediaType" | "bytes"> & {
    readonly mail?: Pick<
        HttpContracts["mailAttachment"]["query"],
        "inboxId" | "messageId"
    >;
};

/** Resolve a stored file or a transient attachment to the correct authenticated reader.
 * @param file - The selected file and, for mail, the originating message.
 * @param action - Which representation to request.
 * @returns A same-origin URL with no provider tokens or external download links.
 */
export function fileUrl(
    file: Pick<ReadableFile, "id" | "mail">,
    action: "download" | "text" | "inline" = "download"
): string {
    if (!file.mail) return attachmentUrl(file.id, action);
    const route = httpOperations.mailAttachment;
    const query = new URLSearchParams({
        inboxId: file.mail.inboxId,
        messageId: file.mail.messageId,
        attachmentId: file.id,
    });
    if (action !== "download")
        query.set(
            "preview",
            action === "inline" ? route.inlinePreview : route.textPreview
        );
    return route.path + "?" + query.toString();
}

/** Build the dashboard file route using the selected representation.
 * @param id - Stored file identifier.
 * @param action - Download, delete or preview the file.
 * @returns The authenticated same-origin URL.
 */
export function attachmentUrl(
    id: string,
    action: "download" | "delete" | "text" | "inline" | "thumbnail" = "download"
): string {
    const { attachmentDelete, attachmentDownload, attachmentText, attachmentThumbnail } =
        httpOperations;
    const item = (path: string) => path.replace("{id}", encodeURIComponent(id));
    switch (action) {
        case "delete": {
            return item(attachmentDelete.path);
        }
        case "text": {
            return `${item(attachmentText.path)}?preview=${attachmentText.preview}`;
        }
        case "thumbnail": {
            return `${item(attachmentThumbnail.path)}?preview=${attachmentThumbnail.preview}`;
        }
        case "inline": {
            return `${item(attachmentDownload.path)}?preview=${attachmentDownload.inlinePreview}`;
        }
        default: {
            return item(attachmentDownload.path);
        }
    }
}
