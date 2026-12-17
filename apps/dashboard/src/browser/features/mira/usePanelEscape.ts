import { useEffectEvent, useLayoutEffect, useRef } from "react";

/** Handle Escape inside the focused panel and leave nested controls in charge first.
 * @param close - Close this panel, or omit to keep the underlying keyboard behavior.
 * @returns A ref for the panel boundary, without a document-wide listener.
 */
export function usePanelEscape<T extends HTMLElement>(close: (() => void) | undefined) {
    const root = useRef<T>(null);
    const enabled = !!close;
    const dismiss = useEffectEvent(() => close?.());
    useLayoutEffect(() => {
        const node = root.current;
        if (!node || !enabled) return;
        function escape(event: KeyboardEvent) {
            if (
                event.key !== "Escape" ||
                event.isComposing ||
                event.defaultPrevented ||
                !(event.target instanceof Element) ||
                event.target.closest("dialog,[popover],[contenteditable=true]")
            )
                return;
            event.preventDefault();
            if (!event.repeat) dismiss();
        }
        node.addEventListener("keydown", escape);
        return () => node.removeEventListener("keydown", escape);
    }, [enabled]);
    return root;
}
