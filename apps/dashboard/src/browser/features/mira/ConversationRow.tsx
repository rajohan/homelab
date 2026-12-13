import { useDraggable } from "@dnd-kit/react";
import type { MiraConversationSummary } from "@homelab/contracts/mira";
import { DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import {
    Archive,
    ArchiveRestore,
    ArrowRightLeft,
    Hash,
    type LucideIcon,
    Mail,
    MailOpen,
    MessageSquare,
    Pencil,
    Trash2,
} from "lucide-react";
import { type ReactNode, useRef, useState } from "react";

import { MIRA } from "./agentAppearance";
import { AgentPicture } from "./AgentPicture";
import { type Destination, isAt, placement } from "./conversationMove";
import { conversationTime } from "./conversationTime";
import { InlineName } from "./InlineName";
import { useSidebar, useSidebarFocus } from "./sidebarContext";
import { UnreadBadge } from "./UnreadBadge";
import { unreadCount } from "./unreadCount";
import { useMenuPoint } from "./useMenuPoint";

/**
 * One conversation in the sidebar: its title, its unread messages and when it was last
 * active. A conversation with unread messages has its title in a stronger weight and
 * their count beside it. A right-click, the context-menu key or Shift+F10 opens its
 * actions, and dragging it onto a channel, an agent or Mira moves it there.
 * @returns A link that opens the conversation, or a field while it is renamed in place.
 */
export function ConversationRow({
    chat,
    place,
}: {
    readonly chat: MiraConversationSummary;
    /** Where the row is listed, such as `agent:<id>`, so each listing is told apart. */
    readonly place: string;
}) {
    const sidebar = useSidebar();
    const key = `chat:${place}:${chat.id}`;
    const link = useRef<HTMLAnchorElement>(null);
    const focus = useSidebarFocus(key);
    const ref = (element: HTMLAnchorElement | null) => {
        link.current = element;
        focus(element);
    };
    const menu = useMenuPoint();
    const [moving, setMoving] = useState(false);
    const archived = chat.archivedAt !== null;
    // Archived conversations drag too, out of the archive. A disabled draggable would be
    // marked aria-disabled, as a link that cannot be opened, with the not-allowed cursor.
    const { isDragSource } = useDraggable({
        id: key,
        type: "conversation",
        data: { chat },
        element: link,
        disabled: sidebar.renaming === key,
    });
    if (sidebar.renaming === key)
        return (
            <InlineName
                label="Conversation name"
                initial={chat.title}
                maxLength={160}
                onDone={(name, keyboard) => {
                    sidebar.setRenaming(undefined);
                    if (keyboard) sidebar.setFocusKey(key);
                    if (name) void sidebar.rename(chat, name);
                }}
            />
        );
    const current = sidebar.selected === chat.id;
    const open: DropdownMenuAction = {
        id: "open",
        label: "Open",
        icon: MessageSquare,
        renderLink: (content) => (
            <Link
                to="/mira/$conversationId"
                params={{ conversationId: chat.id }}
                onClick={() => sidebar.open(chat, place)}
            >
                {content}
            </Link>
        ),
    };
    const remove: DropdownMenuAction = {
        id: "delete",
        label: "Delete conversation",
        icon: Trash2,
        danger: true,
        onSelect: () => sidebar.remove(chat, place),
    };
    const unread = chat.unread > 0;
    const mark: DropdownMenuAction = unread
        ? {
              id: "read",
              label: "Mark as read",
              icon: MailOpen,
              onSelect: () => sidebar.mark(chat, true),
          }
        : {
              id: "unread",
              label: "Mark as unread",
              icon: Mail,
              onSelect: () => sidebar.mark(chat, false),
          };
    const move: DropdownMenuAction = {
        id: "move",
        label: archived ? "Restore to…" : "Move to…",
        icon: ArrowRightLeft,
        onSelect: () => {
            setMoving(true);
            menu.reopen(link.current);
        },
    };
    const actions: DropdownMenuAction[] = archived
        ? [
              open,
              mark,
              {
                  id: "restore",
                  label: "Restore",
                  icon: ArchiveRestore,
                  onSelect: () => sidebar.restore(chat),
              },
              move,
              remove,
          ]
        : [
              open,
              mark,
              {
                  id: "rename",
                  label: "Rename",
                  icon: Pencil,
                  onSelect: () => sidebar.setRenaming(key),
              },
              move,
              {
                  id: "archive",
                  label: "Archive",
                  icon: Archive,
                  onSelect: () => sidebar.archive(chat, place),
              },
              remove,
          ];
    const at = placement(chat);
    const to = (
        id: string,
        section: string,
        label: string,
        look: { icon: LucideIcon } | { picture: ReactNode },
        destination: Destination
    ): DropdownMenuAction => ({
        id,
        section,
        label,
        ...look,
        disabled: isAt(at, destination),
        onSelect: () => sidebar.move(chat, destination),
    });
    const destinations: DropdownMenuAction[] = [
        ...sidebar.channels.map((entry) =>
            to(
                `channel:${entry.id}`,
                "Channels",
                `#${entry.name}`,
                { icon: Hash },
                {
                    to: "channel",
                    channel: entry.id,
                }
            )
        ),
        to(
            "mira",
            "Agents",
            `${MIRA.name} (${MIRA.title})`,
            { picture: <AgentPicture agent="mira" size="xs" /> },
            {
                to: "agent",
                agent: null,
            }
        ),
        ...sidebar.agents.map((entry) =>
            to(
                `agent:${entry.id}`,
                "Agents",
                entry.title ? `${entry.name} (${entry.title})` : entry.name,
                { picture: <AgentPicture agent={entry} size="xs" /> },
                { to: "agent", agent: entry.id }
            )
        ),
    ];
    return (
        <div className="flex items-center">
            <Link
                ref={ref}
                title={chat.title}
                to="/mira/$conversationId"
                params={{ conversationId: chat.id }}
                onClick={(event) => {
                    // A modified click opens the conversation elsewhere, such as a new tab.
                    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
                        sidebar.onSelect?.();
                    else sidebar.open(chat, place);
                }}
                draggable={false}
                // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- The drag library gives an element without a role the button role; this one stays a link.
                role="link"
                aria-current={current ? "page" : undefined}
                aria-keyshortcuts="Shift+F10"
                onContextMenu={(event) => {
                    setMoving(false);
                    menu.open(event);
                }}
                data-dragging={isDragSource || undefined}
                className={`flex min-h-9 min-w-0 flex-1 items-center gap-2 rounded-lg px-2.5 py-1.5 text-sm transition-colors select-none data-dragging:opacity-40 pointer-coarse:min-h-11 ${current ? "bg-primary-700 text-primary-50" : "text-primary-300 hover:bg-primary-800 hover:text-primary-50"}`}
            >
                <span
                    className={`min-w-0 flex-1 truncate ${unread ? "font-semibold text-primary-50" : "font-medium"}`}
                >
                    {chat.title}
                    {unread && (
                        <span className="sr-only">
                            , {unreadCount(chat.unread)} unread
                        </span>
                    )}
                </span>
                <UnreadBadge count={chat.unread} />
                <time
                    dateTime={chat.updatedAt}
                    className="shrink-0 text-xs text-primary-400 tabular-nums"
                >
                    {conversationTime(chat.updatedAt, sidebar.now)}
                </time>
            </Link>
            <DropdownMenu
                label={`Actions for ${chat.title}`}
                actions={actions}
                triggerClassName="hidden pointer-coarse:inline-flex"
            />
            {menu.point && (
                <DropdownMenu
                    point={menu.point}
                    label={
                        moving
                            ? `${archived ? "Restore" : "Move"} ${chat.title} to`
                            : `Actions for ${chat.title}`
                    }
                    actions={moving ? destinations : actions}
                />
            )}
        </div>
    );
}
