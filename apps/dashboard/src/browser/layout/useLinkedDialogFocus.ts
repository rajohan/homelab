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
    const previous = useRef(id);
    useEffect(() => {
        const closed = previous.current;
        previous.current = id;
        if (closed === undefined || id !== undefined) return;

        // Give the dialog time to restore its own opener before using the fallback.
        const frame = requestAnimationFrame(() => {
            // A persistent navigation link can outlive the actual opener.
            const active = document.activeElement;
            if (
                (active !== document.body && !active?.matches("aside a, header nav a")) ||
                document.querySelector('[role="dialog"]')
            )
                return;
            if (typeof target === "string")
                document
                    .querySelector<HTMLElement>(`#${CSS.escape(`${target}-${closed}`)}`)
                    ?.focus();
            else target?.current?.focus({ preventScroll: true });
            if (document.activeElement === active)
                document
                    .querySelector<HTMLElement>("#main-content")
                    ?.focus({ preventScroll: true });
        });
        return () => cancelAnimationFrame(frame);
    }, [id, target]);
}
