import type { MiraConversationSummary, MiraTask } from "@homelab/contracts/mira";
import { createContext, type KeyboardEvent, type PointerEvent, useContext } from "react";

import type { DropTarget } from "./conversationMove";

export type Item = { task: MiraTask } | { chat: MiraConversationSummary };
export type Lane = MiraTask["status"] | DropTarget;
export type Gesture = PointerEvent<HTMLElement> | KeyboardEvent<HTMLElement>;
type Surface = {
    readonly start: (event: Gesture, item: Item) => void;
    readonly register: (node: HTMLElement, value: Lane) => () => void;
    readonly active?: HTMLElement | undefined;
    readonly over?: string | undefined;
};
export const MoveContext = createContext<Surface | null>(null);

/** Attach a group or board lane to the surrounding move surface.
 * @param value - The destination, absent while a move is pending.
 * @returns A ref callback and a highlight flag for this specific destination.
 */
export function useDestination(value: Lane | undefined) {
    const surface = useContext(MoveContext);
    return {
        ref: (node: HTMLElement | null) => {
            if (!node || !surface || value === undefined) return;
            return surface.register(node, value);
        },
        isDropTarget:
            surface?.over !== undefined &&
            value !== undefined &&
            surface.over === laneKey(value),
    };
}
/** Identify a destination within one move surface.
 * @param value - Task state or conversation destination.
 * @returns The local key used to highlight the hovered target.
 */
export function laneKey(value: Lane) {
    return typeof value === "string" ? value : JSON.stringify(value);
}
