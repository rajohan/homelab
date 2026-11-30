import { api } from "../../api/client";
import { uploadChatAttachment } from "./uploadChatAttachment";

/** Attach a file explicitly selected by the operator to the active browser's chat.
 * @param file - File chosen on the device or just received from the controlled page.
 * @param fileId - Stable ID for one file, including a retry after recent verification.
 * @param accessId - Browser grant for the destination chat.
 * @param epoch - Operator control generation.
 * @param signal - Cancels the upload or link operation.
 * @returns The verified attachment for the current conversation.
 */
export async function attachBrowserFile(
    file: File,
    fileId: string,
    accessId: string,
    epoch: string,
    signal: AbortSignal
) {
    const attachment = await uploadChatAttachment(file, fileId, signal);
    return api.mira.browser.attach.mutate(
        { id: accessId, epoch, fileId: attachment.id },
        { signal }
    );
}
