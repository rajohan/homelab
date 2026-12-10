import { httpOperations } from "@homelab/contracts/generated/http";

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
