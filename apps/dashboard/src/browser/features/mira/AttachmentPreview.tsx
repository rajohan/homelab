import { describeFile } from "@homelab/contracts/files";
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
import * as v from "valibot";

import { ChatDiffPreview } from "./ChatDiffPreview";

/**
 * Preview passive images or bounded extracted document text in the shared scrollable modal.
 * @returns A safe preview and a direct authenticated download of the original file.
 */
export function AttachmentPreview({
    file,
    onClose,
    changePreview = false,
}: {
    readonly file: Pick<MiraAttachment, "id" | "name" | "mediaType" | "bytes">;
    readonly onClose: () => void;
    readonly changePreview?: boolean;
}) {
    const image = describeFile(file).kind === "image";
    const url = `/api/mira/files/${file.id}`;
    const text = useQuery({
        queryKey: ["operations", "mira", "file-text", file.id],
        enabled: !image,
        queryFn: async ({ signal }) => {
            const response = await fetch(`${url}?preview=text`, { signal });
            if (!response.ok)
                throw new Error(
                    "The document preview is unavailable. You can download the original file."
                );
            return v.parse(
                v.object({ text: v.string(), truncated: v.boolean() }),
                await response.json()
            );
        },
    });
    return (
        <Modal title={file.name} onClose={onClose} size="wide">
            <div className="space-y-4">
                {image && (
                    <img
                        src={`${url}?preview=1`}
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
                {(!changePreview || text.data?.truncated || text.isError) && (
                    <ActionGroup>
                        <a
                            href={url}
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
                )}
            </div>
        </Modal>
    );
}
