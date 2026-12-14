import { useEffect, useRef } from "react";

/**
 * Recover focus when a URL opened a dialog without an opener on this page.
 * @param id - Linked record, or undefined once closed.
 * @param prefix - Optional ID prefix for a matching card on the page.
 */
export function useLinkedDialogFocus(id: string | number | undefined, prefix?: string) {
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
            if (prefix)
                document
                    .querySelector<HTMLElement>(`#${CSS.escape(`${prefix}-${closed}`)}`)
                    ?.focus();
            if (document.activeElement === active)
                document
                    .querySelector<HTMLElement>("#main-content")
                    ?.focus({ preventScroll: true });
        });
        return () => cancelAnimationFrame(frame);
    }, [id, prefix]);
}
