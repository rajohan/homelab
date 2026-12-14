import { type RefObject, useLayoutEffect } from "react";

/** Close a disabled menu before another selection, or on native window blur when requested.
 * @returns No additional elements in the menu.
 */
export function MenuDismissal({
    close,
    disabled,
    closeOnWindowBlur,
    trigger,
}: {
    readonly close: () => void;
    readonly disabled: boolean;
    readonly closeOnWindowBlur: boolean;
    readonly trigger: RefObject<HTMLButtonElement | null>;
}) {
    useLayoutEffect(() => {
        if (disabled) {
            close();
            trigger.current?.focus({ preventScroll: true });
            return;
        }
        if (!closeOnWindowBlur) return;
        window.addEventListener("blur", close);
        return () => window.removeEventListener("blur", close);
    }, [close, disabled, closeOnWindowBlur, trigger]);
    return null;
}
