import { useDroppable } from "@dnd-kit/react";
import { buttonStyles, DropdownMenu } from "@homelab/ui";
import { ChevronDown, ChevronRight, type LucideIcon, Plus } from "lucide-react";
import { type ReactNode, useId } from "react";

import type { DropTarget } from "./conversationMove";
import { SIDEBAR_ADD, SIDEBAR_MENU_ROOM } from "./sidebarColumn";
import { useSidebarFocus } from "./sidebarContext";
import { useSidebarOpen } from "./sidebarOpen";
import { UnreadBadge } from "./UnreadBadge";
import { unreadCount } from "./unreadCount";
import { useMenuPoint } from "./useMenuPoint";

/** A titled part of the sidebar, such as Channels or Agents, that opens and closes and
 * stays as the operator left it in this browser. A section that adds something, such as
 * a channel, has an add button, and a right-click, the context-menu key or Shift+F10 in
 * it opens a menu with the same action. Its groups and rows open their own menus. A
 * section that takes conversations, such as Archived, takes them dropped anywhere on it.
 * Closed, it counts the unread messages in its conversations beside its title.
 * @returns The heading with an optional count and add button, and the section's groups,
 * indented, while it is open.
 */
export function SidebarSection({
    id,
    title,
    count,
    unread = 0,
    initiallyOpen = true,
    forceOpen = false,
    add,
    drop,
    children,
}: {
    /** The section's key in the remembered open and closed state. */
    readonly id: string;
    readonly title: string;
    readonly count?: number | undefined;
    /** The unread messages in the section's conversations. */
    readonly unread?: number;
    readonly initiallyOpen?: boolean;
    /** Show the section open whatever was remembered, as a search does. */
    readonly forceOpen?: boolean;
    /** The action beside the title, such as New channel or Manage agents. */
    readonly add?: {
        readonly icon?: LucideIcon;
        readonly label: string;
        readonly onSelect: () => void;
    };
    /** What dropping a conversation on the section does, such as archiving it. */
    readonly drop?: DropTarget;
    readonly children: ReactNode;
}) {
    const [remembered, setOpen] = useSidebarOpen(`section:${id}`, initiallyOpen);
    const open = forceOpen || remembered;
    const content = useId();
    const focus = useSidebarFocus(`group:${id}`);
    const menu = useMenuPoint();
    const ActionIcon = add?.icon ?? Plus;
    const Chevron = open ? ChevronDown : ChevronRight;
    const { ref: dropRef, isDropTarget } = useDroppable({
        id: `drop:section:${id}`,
        accept: ["conversation"],
        ...(drop && { data: drop }),
        disabled: !drop,
    });
    return (
        <section
            ref={dropRef}
            aria-label={title}
            // A closed section sits right under the one above.
            className={open ? "pb-2" : undefined}
            onContextMenu={(event) => {
                if (event.nativeEvent.defaultPrevented) return;
                // The list's own menu belongs to the space outside the sections.
                event.stopPropagation();
                if (add)
                    menu.open(
                        event,
                        event.target instanceof HTMLElement
                            ? event.target
                            : event.currentTarget
                    );
            }}
        >
            <div
                data-target={isDropTarget || undefined}
                className="flex min-h-9 items-center justify-between gap-2 rounded-lg data-target:bg-accent-400/15 data-target:ring-1 data-target:ring-accent-400"
            >
                <h3
                    ref={forceOpen ? focus : undefined}
                    tabIndex={forceOpen ? -1 : undefined}
                    className="min-w-0 flex-1"
                >
                    <button
                        ref={forceOpen ? undefined : focus}
                        type="button"
                        aria-expanded={open}
                        aria-controls={content}
                        aria-keyshortcuts={add ? "Shift+F10" : undefined}
                        disabled={forceOpen}
                        onClick={() => setOpen(!open)}
                        className="flex min-h-9 w-full items-center gap-1 rounded-lg ps-1.5 pe-0 text-xs font-medium text-primary-400 transition-colors hover:text-primary-100 disabled:cursor-default hover:disabled:text-primary-400"
                    >
                        <Chevron size={14} aria-hidden="true" className="shrink-0" />
                        <span className="truncate">
                            {title}
                            {!open && unread > 0 && (
                                <span className="sr-only">
                                    , {unreadCount(unread)} unread
                                </span>
                            )}
                        </span>
                        {!open && <UnreadBadge count={unread} />}
                        {count !== undefined && (
                            <span
                                className={`ml-auto w-8 shrink-0 text-center tabular-nums pointer-coarse:w-11 ${SIDEBAR_MENU_ROOM}`}
                            >
                                <span className="sr-only">, </span>
                                {count}
                            </span>
                        )}
                    </button>
                </h3>
                {add && (
                    <button
                        type="button"
                        aria-label={add.label}
                        title={add.label}
                        onClick={add.onSelect}
                        className={buttonStyles({
                            variant: "ghost",
                            size: "sm",
                            className: `${SIDEBAR_ADD} ${SIDEBAR_MENU_ROOM}`,
                        })}
                    >
                        <ActionIcon size={16} aria-hidden="true" />
                    </button>
                )}
                {menu.point && add && (
                    <DropdownMenu
                        point={menu.point}
                        label={`${title} actions`}
                        actions={[
                            {
                                id: "add",
                                label: add.label,
                                icon: ActionIcon,
                                onSelect: add.onSelect,
                            },
                        ]}
                    />
                )}
            </div>
            <div id={content} hidden={!open} className="pl-2">
                {open && children}
            </div>
        </section>
    );
}
