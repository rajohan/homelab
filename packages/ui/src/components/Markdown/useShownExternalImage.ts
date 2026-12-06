import { useSyncExternalStore } from "react";

const shown = new Set<string>();
const listeners = new Set<() => void>();

function subscribe(listener: () => void) {
    listeners.add(listener);
    return () => {
        listeners.delete(listener);
    };
}

/** Allow an external image to be fetched wherever it is displayed, until the page is reloaded.
 * @param src - Address of the image.
 */
export function showExternalImage(src: string) {
    shown.add(src);
    for (const listener of listeners) listener();
}

/** Tell whether the reader chose to show every one of these external images.
 * @param sources - Addresses of the images.
 * @returns Whether all of them may be fetched.
 */
export function useShownExternalImages(sources: readonly string[]) {
    return useSyncExternalStore(
        subscribe,
        () => sources.every((src) => shown.has(src)),
        () => false
    );
}

/** Remember which external images the reader chose to show, until the page is reloaded.
 * The choice is kept outside the image component, which is created again whenever its
 * Markdown is rendered again, for example while a reply is still arriving.
 * @param src - Address of the image.
 * @returns Whether the image may be fetched, and the action that allows it.
 */
export function useShownExternalImage(src: string) {
    const visible = useShownExternalImages([src]);
    return [visible, () => showExternalImage(src)] as const;
}
