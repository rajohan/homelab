import { describeFile } from "@homelab/contracts/files";
import { attachmentText } from "@homelab/contracts/generated/httpValidators";
import type { MiraAttachment } from "@homelab/contracts/mira";
import {
    ActionGroup,
    buttonStyles,
    ErrorNotice,
    LoadingState,
    Modal,
    TextFilePreview,
} from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { Download } from "lucide-react";

import { attachmentUrl } from "./attachmentUrl";
import { ChatDiffPreview } from "./ChatDiffPreview";

/**
 * Preview passive images or bounded extracted document text in the shared scrollable modal.
 * @returns A safe preview and a direct authenticated download of the original file.
 */
export function AttachmentPreview({
    file,
    onClose,
}: {
    readonly file: Pick<MiraAttachment, "id" | "name" | "mediaType" | "bytes">;
    readonly onClose: () => void;
}) {
    const image = describeFile(file).kind === "image";
    const text = useQuery({
        queryKey: ["operations", "mira", "file-text", file.id],
        enabled: !image,
        queryFn: async ({ signal }) => {
            const response = await fetch(attachmentUrl(file.id, "text"), { signal });
            if (!response.ok)
                throw new Error(
                    "The document preview is unavailable. You can download the original file."
                );
            const preview: unknown = await response.json();
            if (!attachmentText.checkOutput(preview))
                throw new Error("The document preview could not be verified.");
            return preview;
        },
    });
    return (
        <Modal title={file.name} onClose={onClose} size="detail">
            <div className="space-y-4">
                {image && (
                    <img
                        src={attachmentUrl(file.id, "inline")}
                        alt={file.name}
                        className="mx-auto max-h-[60dvh] max-w-full rounded-lg object-contain"
                    />
                )}
                {!image && text.isPending && <LoadingState label="Reading document…" />}
                {text.error && <ErrorNotice error={text.error} />}
                {text.data?.text.startsWith("diff --git ") ? (
                    <ChatDiffPreview
                        text={text.data.text}
                        truncated={text.data.truncated}
                    />
                ) : (
                    text.data && (
                        <TextFilePreview
                            name={file.name}
                            mediaType={file.mediaType}
                            text={text.data.text}
                            truncated={text.data.truncated}
                        />
                    )
                )}
                <ActionGroup>
                    <a
                        href={attachmentUrl(file.id)}
                        download={file.name}
                        className={buttonStyles({
                            variant: "secondary",
                            fullWidth: true,
                        })}
                    >
                        <Download size={16} aria-hidden="true" />
                        Download
                    </a>
                </ActionGroup>
            </div>
        </Modal>
    );
}
