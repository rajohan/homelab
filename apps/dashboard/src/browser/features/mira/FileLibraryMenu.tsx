import type { MiraLibraryFile } from "@homelab/contracts/mira";
import { DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { Download, Eye, MessageSquare, Paperclip, Trash2 } from "lucide-react";
import type { ReactNode } from "react";

import { attachmentUrl } from "./attachmentUrl";
import { fileChatLabel } from "./libraryFile";

/**
 * Offer one library file's actions: open, download, show in its chat, attach and delete.
 * @returns A compact "More actions" menu for the file.
 */
export function FileLibraryMenu({
    file,
    onOpen,
    onAttach,
    onDelete,
    onNavigate,
    triggerClassName,
}: {
    readonly file: MiraLibraryFile;
    readonly onOpen: () => void;
    /** Attach the file to the message being written; only the composer's picker offers it. */
    readonly onAttach?: (() => void) | undefined;
    readonly onDelete: () => void;
    /** Called when the menu leaves the library for the file's chat. */
    readonly onNavigate?: (() => void) | undefined;
    readonly triggerClassName?: string | undefined;
}) {
    const chat = file.conversation;
    const actions: DropdownMenuAction[] = [
        { id: "open", label: "Open", icon: Eye, onSelect: onOpen },
        {
            id: "download",
            label: "Download",
            icon: Download,
            renderLink: (content) => (
                <a href={attachmentUrl(file.id)} download={file.name}>
                    {content}
                </a>
            ),
        },
        ...(chat
            ? [
                  {
                      id: "chat",
                      label: fileChatLabel(chat),
                      icon: MessageSquare,
                      renderLink: (content: ReactNode) => (
                          <Link
                              to="/mira/$conversationId"
                              params={{ conversationId: chat.id }}
                              search={chat.messageId ? { message: chat.messageId } : {}}
                              onClick={onNavigate}
                          >
                              {content}
                          </Link>
                      ),
                  },
              ]
            : []),
        ...(onAttach
            ? [{ id: "attach", label: "Attach", icon: Paperclip, onSelect: onAttach }]
            : []),
        { id: "delete", label: "Delete", icon: Trash2, danger: true, onSelect: onDelete },
    ];
    return (
        <DropdownMenu
            label={`More actions for ${file.name}`}
            actions={actions}
            triggerClassName={triggerClassName}
        />
    );
}
