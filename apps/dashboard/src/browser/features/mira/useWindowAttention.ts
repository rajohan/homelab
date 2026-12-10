import { useSyncExternalStore } from "react";

function subscribe(notify: () => void) {
    // Focus that moves into a frame, such as the browser workspace, blurs the window while
    // the document keeps it, so a blur is read once focus has settled.
    let pending: ReturnType<typeof setTimeout> | undefined;
    const settled = () => {
        clearTimeout(pending);
        pending = setTimeout(notify, 0);
    };
    document.addEventListener("visibilitychange", notify);
    globalThis.addEventListener("focus", notify);
    globalThis.addEventListener("blur", settled);
    return () => {
        clearTimeout(pending);
        document.removeEventListener("visibilitychange", notify);
        globalThis.removeEventListener("focus", notify);
        globalThis.removeEventListener("blur", settled);
    };
}

const attentive = () => document.visibilityState === "visible" && document.hasFocus();

/**
 * Whether the operator can be looking at the dashboard: its tab is shown and its window
 * has focus, in the browser and in the Windows client alike.
 * @returns True while the page is visible and focused.
 */
export function useWindowAttention(): boolean {
    return useSyncExternalStore(subscribe, attentive, () => false);
}
