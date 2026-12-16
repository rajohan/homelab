import { type MouseEvent, useState } from "react";

/** Where a context menu opens, and what takes focus when it closes. */
export interface MenuPoint {
    readonly pointer?: boolean;
    readonly x: number;
    readonly y: number;
    readonly restoreFocus: () => void;
}

/**
 * Below the start of an element, for a menu the keyboard or another menu asked for.
 * @param element - The element the menu acts on, which takes focus when it closes.
 * @returns The point.
 */
function below(element: HTMLElement): MenuPoint {
    const rect = element.getBoundingClientRect();
    return {
        x: rect.left + 12,
        y: rect.bottom,
        restoreFocus: () => element.focus({ preventScroll: true }),
    };
}

/**
 * Open a menu at the pointer on a right-click, or below the focused element when the
 * context-menu key or Shift+F10 asks for it, as the shared dropdown's `point`. The
 * element is the handler's own unless another, such as the focused one, is given.
 * @returns The current point, a contextmenu handler, and a way to open a menu again
 * where the last one was, or below an element, as a submenu does.
 */
export function useMenuPoint() {
    const [point, setPoint] = useState<MenuPoint>();
    const open = (
        event: MouseEvent<HTMLElement>,
        element: HTMLElement = event.currentTarget
    ) => {
        event.preventDefault();
        const rect = element.getBoundingClientRect();
        // A menu asked for from the keyboard has no pointer position inside the element.
        const pointer =
            (event.clientX || event.clientY) &&
            event.clientX >= rect.left &&
            event.clientX <= rect.right &&
            event.clientY >= rect.top &&
            event.clientY <= rect.bottom;
        setPoint(
            pointer
                ? {
                      pointer: true,
                      x: event.clientX,
                      y: event.clientY,
                      restoreFocus: () => element.focus({ preventScroll: true }),
                  }
                : below(element)
        );
    };
    const reopen = (element: HTMLElement | null) => {
        // Once the first menu has closed and given focus back, two frames later, so the
        // next one keeps the focus it takes.
        requestAnimationFrame(() =>
            requestAnimationFrame(() =>
                setTimeout(() => {
                    if (element)
                        setPoint((current) =>
                            current ? { ...current } : below(element)
                        );
                }, 0)
            )
        );
    };
    return { point, open, reopen };
}
