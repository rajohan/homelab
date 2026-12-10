import type { MiraAttachment } from "@homelab/contracts/mira";
import { Modal } from "@homelab/ui";
import { Files } from "lucide-react";
import { useRef } from "react";

import { FileLibrary } from "./FileLibrary";
import { libraryAttachment } from "./libraryFile";

/**
 * Choose stored files for the message being written from the full library.
 * @returns A full-screen dialog that hands the chosen files back and closes.
 */
export function FileLibraryPicker({
    attached,
    onAttach,
    onClose,
}: {
    /** How many files the message already carries, of the 8 it can. */
    readonly attached: number;
    readonly onAttach: (file: MiraAttachment) => void;
    readonly onClose: () => void;
}) {
    const body = useRef<HTMLElement>(null);
    return (
        <Modal
            title="Attach from library"
            icon={Files}
            size="screen"
            contentRef={body}
            onClose={onClose}
        >
            <FileLibrary
                scrollRef={body}
                onNavigate={onClose}
                picker={{
                    room: Math.max(0, 8 - attached),
                    onAttach: (files) => {
                        for (const file of files) onAttach(libraryAttachment(file));
                        onClose();
                    },
                }}
            />
        </Modal>
    );
}
