import { useDroppable } from "@dnd-kit/react";
import { DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import { ChevronDown, ChevronRight } from "lucide-react";
import { type ReactNode, useId } from "react";

import type { Destination } from "./conversationMove";
import { type ConversationFilter, ConversationRows } from "./ConversationRows";
import { useSidebarFocus } from "./sidebarContext";
import { useSidebarOpen } from "./sidebarOpen";
import { useMenuPoint } from "./useMenuPoint";

/** What a group does with a conversation dropped on it: move it to `destination`. */
export type GroupTarget = { readonly destination: Destination };

/** A channel, an agent or Mira, which opens to show its conversations. A right-click, the
 * context-menu key or Shift+F10 on it opens its actions, and it takes conversations
 * dropped on it.
 * @returns The group's heading and, while it is open, its conversations.
 */
export function ThreadGroup({
    id,
    label,
    leading,
    trailing,
    filter,
    actions,
    initiallyOpen = false,
    target,
}: {
    /** The group's key, such as `agent:<id>`, for its focus and open state. */
    readonly id: string;
    readonly label: string;
    readonly leading: ReactNode;
    readonly trailing?: ReactNode;
    readonly filter: ConversationFilter;
    readonly actions: readonly DropdownMenuAction[];
    readonly initiallyOpen?: boolean;
    /** What dropping on the group does. */
    readonly target: GroupTarget;
}) {
    const focus = useSidebarFocus(`group:${id}`);
    const menu = useMenuPoint();
    const [open, setOpen] = useSidebarOpen(id, initiallyOpen);
    const content = useId();
    const { ref: dropRef, isDropTarget } = useDroppable({
        id: `drop:${id}`,
        accept: ["conversation"],
        data: target,
    });
    const Chevron = open ? ChevronDown : ChevronRight;
    return (
        <div>
            <div
                ref={dropRef}
                data-target={isDropTarget || undefined}
                className="flex items-center gap-0.5 rounded-lg data-target:bg-accent-400/15 data-target:ring-1 data-target:ring-accent-400"
            >
                <button
                    ref={focus}
                    type="button"
                    aria-expanded={open}
                    aria-controls={content}
                    aria-keyshortcuts="Shift+F10"
                    onClick={() => setOpen(!open)}
                    onContextMenu={menu.open}
                    className="flex min-h-9 min-w-0 flex-1 items-center gap-1.5 rounded-lg px-1.5 text-sm text-primary-200 transition-colors select-none hover:bg-primary-800 hover:text-primary-50 pointer-coarse:min-h-11"
                >
                    <Chevron size={14} aria-hidden="true" className="shrink-0" />
                    {leading}
                    <span className="truncate font-medium">{label}</span>
                    {trailing}
                </button>
                <DropdownMenu
                    label={`Actions for ${label}`}
                    actions={actions}
                    triggerClassName="hidden pointer-coarse:inline-flex"
                />
                {menu.point && (
                    <DropdownMenu
                        point={menu.point}
                        label={`Actions for ${label}`}
                        actions={actions}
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
