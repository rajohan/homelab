import type { MiraAttachment } from "@homelab/contracts/mira";
import { Inspector, Notice } from "@homelab/ui";
import { Files } from "lucide-react";
import { useState } from "react";

import { FileLibrary } from "./FileLibrary";
import { libraryAttachment } from "./libraryFile";
import { type AttachmentLimits, chatLimits } from "./uploadChatAttachment";

/**
 * Choose stored files for the message being written from the full library.
 * @returns A dedicated library view that hands the chosen files back and closes.
 */
export function FileLibraryPicker({
    attached,
    limits = chatLimits,
    returnTo = "chat",
    onAttach,
    onClose,
}: {
    readonly attached: readonly MiraAttachment[];
    readonly limits?: AttachmentLimits;
    readonly returnTo?: string;
    readonly onAttach: (file: MiraAttachment) => void;
    readonly onClose: () => void;
}) {
    const [error, setError] = useState("");
    return (
        <Inspector
            title="Attach from library"
            icon={Files}
            editor
            returnTo={returnTo}
            onClose={onClose}
        >
            {error && (
                <div className="mb-3">
                    <Notice tone="warning">{error}</Notice>
                </div>
            )}
            <FileLibrary
                onNavigate={onClose}
                picker={{
                    room: Math.max(0, limits.count - attached.length),
                    onAttach: (files) => {
                        const fresh = files.filter(
                            (file) => !attached.some((item) => item.id === file.id)
                        );
                        if (
                            limits.totalBytes !== undefined &&
                            [...attached, ...fresh].reduce(
                                (sum, file) => sum + file.bytes,
                                0
                            ) > limits.totalBytes
                        ) {
                            setError(
                                "Attachments must total no more than " +
                                    limits.totalBytes / (1024 * 1024) +
                                    " MiB."
                            );
                            return;
                        }
                        for (const file of fresh) onAttach(libraryAttachment(file));
                        onClose();
                    },
                }}
            />
        </Inspector>
    );
}
