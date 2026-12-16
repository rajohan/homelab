import type { ToolContracts } from "@homelab/contracts/generated/tools";
import { DropdownMenu, type DropdownMenuAction, IconButton } from "@homelab/ui";
import {
    Archive,
    ArchiveRestore,
    Flag,
    FlagOff,
    Inbox,
    type LucideIcon,
    Mail,
    MailOpen,
    Star,
    StarOff,
    Trash2,
} from "lucide-react";

type Command = ToolContracts["mira_mail_organize"];
export type MailAction = Command["input"]["action"];
export type MessageFlags = Command["output"];
export type MailControls = {
    readonly pending: string | undefined;
    readonly change: (id: string, action: MailAction) => void;
};

/** Offer only actions valid for this particular message, including one-step recovery.
 * @returns A star and action menu, or a single Restore action in Trash.
 */
export function MailActions({
    message,
    controls,
    compact = false,
}: {
    readonly message: MessageFlags & {
        readonly messageId: string;
        readonly sent: boolean;
        readonly subject: string;
    };
    readonly controls: MailControls;
    readonly compact?: boolean;
}) {
    const { messageId, unread, important, sent, archived, trashed, starred } = message;
    const subject = message.subject || "(No subject)";
    const disabled = controls.pending !== undefined;
    const busy = controls.pending === messageId;
    if (trashed)
        return (
            <IconButton
                icon={ArchiveRestore}
                label={"Restore " + subject}
                disabled={disabled}
                busy={busy}
                onClick={() => controls.change(messageId, "restore")}
            />
        );
    const item = (
        id: MailAction,
        label: string,
        icon: LucideIcon
    ): DropdownMenuAction => ({
        id,
        label,
        icon,
        danger: id === "trash",
        onSelect: () => controls.change(messageId, id),
    });
    const actions: DropdownMenuAction[] = [
        unread
            ? item("markRead", "Mark as read", MailOpen)
            : item("markUnread", "Mark as unread", Mail),
        important
            ? item("unmarkImportant", "Remove importance", FlagOff)
            : item("markImportant", "Mark as important", Flag),
    ];
    if (compact)
        actions.push(
            starred ? item("unstar", "Remove star", StarOff) : item("star", "Star", Star)
        );
    if (!sent)
        actions.push(
            archived
                ? item("moveToInbox", "Move to Inbox", Inbox)
                : item("archive", "Archive", Archive)
        );
    actions.push(item("trash", "Move to Trash", Trash2));
    const menu = (
        <DropdownMenu
            label={"Actions for " + subject}
            disabled={disabled}
            actions={actions}
        />
    );
    if (compact) return menu;
    return (
        <div className="flex shrink-0 items-center gap-1">
            <IconButton
                icon={Star}
                label={(starred ? "Unstar " : "Star ") + subject}
                className={
                    starred ? "text-amber-300 [&_svg]:fill-current" : "text-primary-400"
                }
                busy={busy}
                disabled={disabled}
                onClick={() => controls.change(messageId, starred ? "unstar" : "star")}
            />
            {menu}
        </div>
    );
}
