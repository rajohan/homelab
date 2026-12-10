import type {
    MiraAgent,
    MiraChannel,
    MiraConversationSummary,
} from "@homelab/contracts/mira";
import { createContext, useContext } from "react";

import type { Destination } from "./conversationMove";
import type { StickyConversation } from "./useUnreadSticky";

/** What every part of the chat sidebar shares: the open conversation, the places a
 * conversation can move to, and the actions its menus and drag and drop take. */
export interface Sidebar {
    readonly selected: string | undefined;
    readonly onSelect: (() => void) | undefined;
    /** The operator opened a conversation listed at `place` from its row or menu. */
    readonly open: (chat: MiraConversationSummary, place: string) => void;
    /** The conversation the Unread view keeps, shown as read, while the operator reads it. */
    readonly sticky: StickyConversation | undefined;
    /** The moment every row's time is shown against. */
    readonly now: Date;
    /** The channels and agents a conversation can move to. */
    readonly channels: readonly MiraChannel[];
    readonly agents: readonly MiraAgent[];
    /** The row being renamed in place, by its focus key. */
    readonly renaming: string | undefined;
    readonly setRenaming: (key: string | undefined) => void;
    /** The row or group that takes focus once it is shown, by its focus key. */
    readonly focusKey: string | undefined;
    readonly setFocusKey: (key: string | undefined) => void;
    readonly rename: (chat: MiraConversationSummary, title: string) => Promise<void>;
    /** Move a conversation to a channel, an agent or Mira. One moved from a menu then
     * takes focus where it went; one dropped there leaves focus be. */
    readonly move: (
        chat: MiraConversationSummary,
        destination: Destination,
        dropped?: boolean
    ) => void;
    /** Archive a conversation listed at `place`, whose heading then takes focus. */
    readonly archive: (chat: MiraConversationSummary, place: string) => void;
    /** Restore an archived conversation to the channel, agent or Mira it had. */
    readonly restore: (chat: MiraConversationSummary) => void;
    /** Ask before deleting a conversation listed at `place`. */
    readonly remove: (chat: MiraConversationSummary, place: string) => void;
    /** Mark a conversation read through its newest message, or unread from the newest
     * message Mira or an agent sent. */
    readonly mark: (chat: MiraConversationSummary, read: boolean) => void;
}

/** The chat sidebar's shared state, present inside its conversation list. */
export const SidebarContext = createContext<Sidebar | null>(null);

/**
 * Read the chat sidebar's shared state.
 * @returns The state its conversation list provides.
 */
export function useSidebar(): Sidebar {
    const sidebar = useContext(SidebarContext);
    if (!sidebar) throw new Error("The chat sidebar is missing.");
    return sidebar;
}

/**
 * Give an element focus when the sidebar asks for it by key, such as a conversation once
 * it shows in the group it moved to.
 * @param key - The element's focus key.
 * @returns A ref callback for the element. It changes when the sidebar asks for the
 * element, so React calls it again for an element already shown.
 */
export function useSidebarFocus(key: string) {
    const { focusKey, setFocusKey } = useSidebar();
    const wanted = focusKey === key;
    return (element: HTMLElement | null) => {
        if (!wanted || !element) return;
        element.focus();
        setFocusKey(undefined);
    };
}
