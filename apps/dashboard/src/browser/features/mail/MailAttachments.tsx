import { httpOperations } from "@homelab/contracts/generated/http";
import { Notice } from "@homelab/ui";

import { AttachmentFileActions } from "../mira/AttachmentFileActions";
import type { ReadableFile } from "../mira/attachmentUrl";

function readable(file: ReadableFile) {
    return (
        !file.mail ||
        (file.bytes > 0 && file.bytes <= httpOperations.mailAttachment.maxBytes)
    );
}

/** Fit attachments to the space inside the message or its delivery review.
 * @param props - The message files and the inspector opener for this message.
 * @returns File controls with unavailable items excluded from preview navigation.
 */
export function MailAttachments({
    files,
    onOpen,
}: {
    readonly files: readonly ReadableFile[];
    readonly onOpen: (file: ReadableFile, available: readonly ReadableFile[]) => void;
}) {
    const available = files.filter((file) => readable(file));
    return (
        <ul className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))] gap-2">
            {files.map((file) => (
                <li
                    key={file.id}
                    className="grid min-w-0 items-center rounded-xl border border-white/10 bg-white/5 p-1"
                >
                    {readable(file) ? (
                        <AttachmentFileActions
                            file={file}
                            onPreview={() => onOpen(file, available)}
                        />
                    ) : (
                        <Notice tone="neutral">
                            <bdi>{file.name}</bdi>{" "}
                            {file.bytes ? "exceeds the 25 MiB limit." : "is empty."}
                        </Notice>
                    )}
                </li>
            ))}
        </ul>
    );
}
