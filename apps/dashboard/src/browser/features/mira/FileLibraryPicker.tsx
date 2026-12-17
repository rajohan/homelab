import type { MiraAttachment } from "@homelab/contracts/mira";
import { Inspector } from "@homelab/ui";
import { Files } from "lucide-react";

import { FileLibrary } from "./FileLibrary";
import { libraryAttachment } from "./libraryFile";
import { messageFileLimit } from "./uploadChatAttachment";

/**
 * Choose stored files for the message being written from the full library.
 * @returns A dedicated library view that hands the chosen files back and closes.
 */
export function FileLibraryPicker({
    attached,
    onAttach,
    onClose,
}: {
    /** How many files are already attached to the message. */
    readonly attached: number;
    readonly onAttach: (file: MiraAttachment) => void;
    readonly onClose: () => void;
}) {
    return (
        <Inspector
            title="Attach from library"
            icon={Files}
            editor
            returnTo="chat"
            onClose={onClose}
        >
            <FileLibrary
                onNavigate={onClose}
                picker={{
                    room: Math.max(0, messageFileLimit - attached),
                    onAttach: (files) => {
                        for (const file of files) onAttach(libraryAttachment(file));
                        onClose();
                    },
                }}
            />
        </Inspector>
    );
}
