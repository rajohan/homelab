import { type ReactNode, useEffect, useRef, useState } from "react";

import { type Gesture, type Item, type Lane, laneKey, MoveContext } from "./moveGesture";
import { trackMove } from "./trackMove";

/** Scope gestures to one board or sidebar and keep the original item version until drop.
 * @param props - Original controls and handlers for starting, dropping or cancelling.
 * @returns The same layout with a live announcement for keyboard moves.
 */
export function MoveSurface({
    children,
    onStart,
    onFinish,
}: {
    readonly children: ReactNode;
    readonly onStart?: (item: Item, keyboard: boolean) => void;
    readonly onFinish: (item: Item, target?: Lane) => void;
}) {
    const [targets] = useState(() => new Map<HTMLElement, Lane>());
    const [drag, setDrag] = useState<{
        active: HTMLElement;
        over: string | undefined;
        message: string;
    }>();
    const cancel = useRef<() => void>(undefined);
    useEffect(() => () => cancel.current?.(), []);
    function register(node: HTMLElement, value: Lane) {
        targets.set(node, value);
        return () => {
            targets.delete(node);
        };
    }
    function start(event: Gesture, item: Item) {
        if (event.defaultPrevented) return;
        if ("key" in event) {
            if (event.key !== " " || event.repeat || event.target !== event.currentTarget)
                return;
        } else if (event.button !== 0 || !event.isPrimary) return;
        cancel.current?.();
        const active = event.currentTarget;
        const keyboard = "key" in event;
        let started = false;
        cancel.current = trackMove(
            event,
            targets,
            (over) => {
                if (!started) {
                    started = true;
                    onStart?.(item, keyboard);
                }
                const lane = over && targets.get(over);
                const message =
                    keyboard && typeof lane === "string"
                        ? "Move to " +
                          lane.replaceAll("_", " ") +
                          ". Use arrows, Space to drop or Escape to cancel."
                        : "";
                setDrag({
                    active,
                    over: lane === undefined ? undefined : laneKey(lane),
                    message,
                });
            },
            (target) => {
                setDrag(undefined);
                onFinish(item, target);
            }
        );
    }
    return (
        <MoveContext value={{ start, register, active: drag?.active, over: drag?.over }}>
            {children}
            <span aria-live="polite" className="sr-only">
                {drag?.message}
            </span>
        </MoveContext>
    );
}
