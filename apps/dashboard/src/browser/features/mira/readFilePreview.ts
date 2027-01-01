import { recordingTypes } from "@homelab/contracts/files";
import { httpOperations } from "@homelab/contracts/generated/http";
import { attachmentText } from "@homelab/contracts/generated/httpValidators";

import { fileUrl, type ReadableFile } from "./attachmentUrl";

const images = new Set([
    "image/png",
    "image/jpeg",
    "image/gif",
    "image/webp",
    "image/svg+xml",
]);
const unavailable = "This preview is unavailable. You can download the original file.";

/** Read a bounded response as a passive image without a persistent URL.
 * @param response - The authenticated image response.
 * @param signal - Cancels decoding when the view closes.
 * @returns A data URL for an image element.
 */
export async function imageSource(response: Response, signal: AbortSignal) {
    const blob = await response.blob();
    signal.throwIfAborted();
    if (blob.size > httpOperations.mailAttachment.maxBytes) throw new Error(unavailable);
    // Keep untrusted drawings in a passive image element. The dashboard allows
    // data images but does not grant blob URLs a wider content policy.
    return new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        const cancel = () => reader.abort();
        signal.addEventListener("abort", cancel, { once: true });
        reader.addEventListener("loadend", () => {
            signal.removeEventListener("abort", cancel);
            if (typeof reader.result === "string") resolve(reader.result);
            else reject(new Error(unavailable));
        });
        reader.readAsDataURL(blob);
    });
}

/** Read the representation selected by the authenticated file endpoint.
 * @param file - The attachment, including its inbox and message for mail.
 * @param representation - Detect mail, media or a PDF page, or request document text.
 * @param signal - Cancels the download when the viewer closes.
 * @param page - A one-based PDF page. Mail detects page one during the initial read.
 * @returns Verified text, document sections, media, an image or a passive PDF page and count.
 */
export async function readFilePreview(
    file: ReadableFile,
    representation: "inline" | "text",
    signal: AbortSignal,
    page?: number
) {
    const url = new URL(fileUrl(file, representation), globalThis.location.href);
    if (page !== undefined) url.searchParams.set("page", String(page));
    const response = await fetch(url, { signal });
    if (!response.ok) throw new Error(unavailable);
    const media = response.headers.get("content-type")?.split(";")[0]?.trim();
    if (media === "application/json" && page === undefined) {
        const content: unknown = await response.json();
        if (!attachmentText.checkOutput(content))
            throw new Error("The document preview could not be verified.");
        if ("sections" in content) return { kind: "document", content } as const;
        return { kind: "text", content } as const;
    }
    if (representation !== "inline" || !media) throw new Error(unavailable);
    if (page === undefined && recordingTypes.has(media)) {
        const blob = await response.blob();
        signal.throwIfAborted();
        if (blob.size === 0 || blob.size > httpOperations.mailAttachment.maxBytes)
            throw new Error(unavailable);
        return { kind: "recording", blob: blob.slice(0, blob.size, media) } as const;
    }
    if (!images.has(media)) throw new Error(unavailable);
    if (response.headers.get("x-homelab-preview") === "pdf") {
        const pages = Number(
            response.headers.get(httpOperations.mailAttachment.pagesHeader)
        );
        if (
            media !== "image/jpeg" ||
            !Number.isSafeInteger(pages) ||
            pages < (page ?? 1) ||
            pages > 0xff_ff_ff_ff
        )
            throw new Error(unavailable);
        return { kind: "pdf", pages, src: await imageSource(response, signal) } as const;
    }
    if (page !== undefined) throw new Error(unavailable);
    return { kind: "image", src: await imageSource(response, signal) } as const;
}
