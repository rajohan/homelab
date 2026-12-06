import { useSyncExternalStore } from "react";

const shown = new Set<string>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
        listeners.delete(listener);
    };
}

/** Remember which external images the reader chose to show, until the page is reloaded.
 * The choice is kept outside the image component, which is created again whenever its
 * Markdown is rendered again, for example while a reply is still arriving.
 * @param src - Address of the image.
 * @returns Whether the image may be fetched, and the action that allows it.
 */
export function useShownExternalImage(src: string) {
    const visible = useSyncExternalStore(
        subscribe,
        () => shown.has(src),
        () => false
    );
    const show = () => {
        shown.add(src);
        for (const listener of listeners) listener();
    };
    return [visible, show] as const;
}
