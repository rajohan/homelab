import { buttonStyles, DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import { Link } from "@tanstack/react-router";
import { ChevronDown, ChevronRight, Plus, SquarePen } from "lucide-react";
import { type ReactNode, useId } from "react";

import type { Destination } from "./conversationMove";
import { type ConversationFilter, ConversationRows } from "./ConversationRows";
import { useDestination } from "./moveGesture";
import { SIDEBAR_ADD } from "./sidebarColumn";
import { useSidebar, useSidebarFocus } from "./sidebarContext";
import { useSidebarOpen } from "./sidebarOpen";
import { UnreadBadge } from "./UnreadBadge";
import { unreadCount } from "./unreadCount";
import { useMenuPoint } from "./useMenuPoint";

/** What a group does with a conversation dropped on it: move it to `destination`. */
export type GroupTarget = { readonly destination: Destination };

/** How a group starts a conversation: the menu's name for it, the add button's fuller
 * name, and the new chat's channel or agent. */
export type GroupStart = {
    readonly label: string;
    readonly title: string;
    readonly search?: { readonly channel: string } | { readonly agent: string };
};

/** A channel, an agent or Mira, which opens to show its conversations. Its add button
 * starts a conversation there; it shows while the pointer or focus is on the group, and
 * always on touch screens. A right-click, the context-menu key or Shift+F10 on it opens
 * its actions, and it takes conversations dropped on it. Closed, it counts its unread
 * messages on the corner of its picture. Listing only unread conversations, it starts
 * open and remembers that view's choice apart.
 * @returns The group's heading and, while it is open, its conversations.
 */
export function ThreadGroup({
    id,
    label,
    leading,
    trailing,
    subtitle,
    filter,
    start,
    actions = [],
    initiallyOpen = false,
    target,
    unread = 0,
}: {
    /** The group's key, such as `agent:<id>`, for its focus and open state. */
    readonly id: string;
    readonly label: string;
    readonly leading: ReactNode;
    readonly trailing?: ReactNode;
    readonly subtitle?: string | null | undefined;
    readonly filter: ConversationFilter;
    readonly start: GroupStart;
    /** What the group's menu offers after starting a conversation. */
    readonly actions?: readonly DropdownMenuAction[];
    readonly initiallyOpen?: boolean;
    /** What dropping on the group does. */
    readonly target: GroupTarget;
    /** The unread messages in the group's conversations. */
    readonly unread?: number;
}) {
    const { onSelect } = useSidebar();
    const focus = useSidebarFocus(`group:${id}`);
    const menu = useMenuPoint();
    const [open, setOpen] = useSidebarOpen(
        filter.unread ? `unread:${id}` : id,
        filter.unread ? true : initiallyOpen
    );
    const counted = !open && unread > 0;
    const content = useId();
    const { ref: dropRef, isDropTarget } = useDestination(target);
    const Chevron = open ? ChevronDown : ChevronRight;
    const startLink = (content: ReactNode, className?: string, label?: string) => (
        <Link
            to="/mira"
            search={{ new: true, ...start.search }}
            onClick={onSelect}
            className={className}
            aria-label={label}
            title={label}
        >
            {content}
        </Link>
    );
    const menuActions: DropdownMenuAction[] = [
        {
            id: "new",
            label: start.label,
            icon: SquarePen,
            renderLink: (content) => startLink(content),
        },
        ...actions,
    ];
    return (
        <div>
            <div
                ref={dropRef}
                data-target={isDropTarget || undefined}
                className="group/row flex items-center rounded-lg data-target:bg-accent-400/15 data-target:ring-1 data-target:ring-accent-400"
            >
                <button
                    ref={focus}
                    type="button"
                    aria-expanded={open}
                    aria-controls={content}
                    aria-keyshortcuts="Shift+F10"
                    onClick={() => setOpen(!open)}
                    onContextMenu={menu.open}
                    className="flex min-h-9 min-w-0 flex-1 items-center gap-1.5 rounded-lg px-1.5 py-1 text-left text-sm text-primary-200 transition-colors select-none hover:bg-primary-800 hover:text-primary-50 pointer-coarse:min-h-11"
                >
                    <Chevron size={14} aria-hidden="true" className="shrink-0" />
                    <span className="relative flex shrink-0">
                        {leading}
                        {counted && (
                            <UnreadBadge
                                count={unread}
                                corner={{ ring: "ring-surface-heading" }}
                            />
                        )}
                    </span>
                    <span className="min-w-0">
                        <span
                            title={label}
                            className={`block truncate ${counted ? "ms-1.5 font-semibold text-primary-50" : "font-medium"}`}
                        >
                            {label}
                            {counted && (
                                <span className="sr-only">
                                    , {unreadCount(unread)} unread
                                </span>
                            )}
                        </span>
                        {subtitle && (
                            <span
                                title={subtitle}
                                className="block truncate text-xs text-primary-400"
                            >
                                {subtitle}
                            </span>
                        )}
                    </span>
                    {trailing}
                </button>
                {startLink(
                    <Plus size={16} aria-hidden="true" />,
                    buttonStyles({
                        variant: "ghost",
                        size: "sm",
                        // The gap sits before the add button: the menu after it is empty on a
                        // mouse, and a gap before it would move the button off the column.
                        className: `${SIDEBAR_ADD} ms-0.5 opacity-0 group-focus-within/row:opacity-100 group-hover/row:opacity-100 focus-visible:opacity-100 pointer-coarse:opacity-100`,
                    }),
                    start.title
                )}
                <DropdownMenu
                    label={`Actions for ${label}`}
                    actions={menuActions}
                    triggerClassName="hidden pointer-coarse:inline-flex"
                />
                {menu.point && (
                    <DropdownMenu
                        point={menu.point}
                        label={`Actions for ${label}`}
                        actions={menuActions}
                    />
                )}
            </div>
            <div
                id={content}
                hidden={!open}
                className="mt-0.5 ml-3 space-y-0.5 border-l border-primary-700 pl-1.5"
            >
                {open && <ConversationRows filter={filter} place={id} />}
            </div>
        </div>
    );
}
