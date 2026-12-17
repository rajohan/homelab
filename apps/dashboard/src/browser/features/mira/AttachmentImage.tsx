import { LoadingState, Notice, RetryNotice } from "@homelab/ui";
import { useState } from "react";

import { attachmentUrl, fileUrl, type ReadableFile } from "./attachmentUrl";

/** Decode the authenticated file as a passive image, including drawings.
 * @param props - The selected attachment and the room available in its viewer.
 * @returns A bounded preview with loading and retry feedback for this file.
 */
export function AttachmentImage({
    file,
    large,
    src,
}: {
    readonly file: ReadableFile;
    readonly large: boolean;
    readonly src?: string | undefined;
}) {
    const [state, setState] = useState<"loading" | "ready" | "failed" | "retrying">(
        "loading"
    );
    return (
        <>
            {state === "loading" && <LoadingState label="Loading image…" />}
            {(state === "failed" || state === "retrying") && (
                <RetryNotice
                    busy={state === "retrying"}
                    onRetry={() => setState("retrying")}
                >
                    <Notice tone="danger">
                        The image could not be displayed. You can download the original
                        file.
                    </Notice>
                </RetryNotice>
            )}
            {state !== "failed" && (
                <img
                    src={
                        src ??
                        (file.mediaType === "application/pdf" && !file.mail
                            ? attachmentUrl(file.id, "thumbnail")
                            : fileUrl(file, "inline"))
                    }
                    alt={file.name}
                    hidden={state !== "ready"}
                    onLoad={() => setState("ready")}
                    onError={() => setState("failed")}
                    className={`mx-auto max-w-full rounded-lg object-contain ${large ? "max-h-[70dvh]" : "max-h-[60dvh]"}`}
                />
            )}
        </>
    );
}
