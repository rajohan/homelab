import { revealListItem } from "@homelab/ui";
import { type RefObject, useEffect, useRef } from "react";

/**
 * Recover focus when a URL opened a dialog without an opener on this page.
 * @param id - Linked record, or undefined once closed.
 * @param target - A matching item's ID prefix or the page's own trigger ref.
 */
export function useLinkedDialogFocus(
    id: string | number | undefined,
    target?: string | RefObject<HTMLElement | null>
) {
    const previous = useRef({ id, target });
    useEffect(() => {
        const { id: closed, target: source } = previous.current;
        previous.current = { id, target };
        if (closed === undefined || id !== undefined) return;

        // A persistent navigation link can outlive the original opener.
        function needsFocus() {
            const active = document.activeElement;
            return (
                (active === document.body || active?.matches("aside a, header nav a")) &&
                !document.querySelector('dialog[open], [role="dialog"]')
            );
        }
        const trigger = () =>
            typeof source === "string"
                ? [
                      ...document.querySelectorAll<HTMLElement>(
                          "#" + CSS.escape(source + "-" + closed)
                      ),
                  ].find((element) => element.getClientRects().length)
                : source?.current;
        if (typeof source === "string" && needsFocus() && !trigger())
            revealListItem(source, String(closed));

        // Let a virtualized list mount the row. Never override a new selection.
        const frame = requestAnimationFrame(() => {
            if (!needsFocus()) return;
            const active = document.activeElement;
            trigger()?.focus({ preventScroll: typeof source !== "string" });
            if (document.activeElement === active)
                document
                    .querySelector<HTMLElement>("#main-content")
                    ?.focus({ preventScroll: true });
        });
        return () => cancelAnimationFrame(frame);
    }, [id, target]);
}
