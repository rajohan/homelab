import {
    type ReactNode,
    type RefObject,
    useEffect,
    useEffectEvent,
    useLayoutEffect,
    useState,
    useSyncExternalStore,
} from "react";

import { scrollViewport } from "../../lib/scrollViewport";
import { VirtualListStore, type VirtualSnapshot } from "./VirtualListStore";

export interface VirtualWindow extends VirtualSnapshot {
    readonly measureElement: (element: Element | null) => void;
}

// Native animated jumps can stop partway when newly measured rows move the
// scroll position after a resize. Only handle the focused viewport itself.
function jumpToEdge(event: KeyboardEvent) {
    const viewport = event.currentTarget;
    if (
        event.defaultPrevented ||
        event.target !== viewport ||
        !(viewport instanceof HTMLElement) ||
        event.altKey ||
        event.ctrlKey ||
        event.metaKey ||
        event.shiftKey ||
        (event.key !== "Home" && event.key !== "End") ||
        viewport.scrollHeight <= viewport.clientHeight
    )
        return;
    event.preventDefault();
    viewport.scrollTo({
        top: event.key === "Home" ? 0 : viewport.scrollHeight,
        behavior: "instant",
    });
}

/**
 * Window rows using immutable layout snapshots compatible with automatic memoization.
 * @returns The caller's rendering of visible rows, overscan and measured spacer sizes.
 */
export function Virtualizer({
    count,
    getKey,
    listRef,
    children,
}: {
    readonly count: number;
    readonly getKey: (index: number) => string;
    readonly listRef: RefObject<HTMLElement | null>;
    readonly children: (window: VirtualWindow) => ReactNode;
}) {
    const [store] = useState(() => new VirtualListStore(count, getKey));
    const attach = useEffectEvent(() => store.configure(count, getKey, listRef.current));
    // The list can move when controls, notices or preceding panels resize.
    useEffect(() => {
        const cleanup = store.mount(listRef.current);
        attach();
        // A responsive table may change both its rows and its scroll owner.
        // Let all container queries settle before publishing new spacers.
        let frame = 0;
        const observer = new ResizeObserver(() => {
            if (!frame)
                frame = requestAnimationFrame(() => {
                    frame = 0;
                    attach();
                });
        });
        let node = listRef.current;
        while (node) {
            observer.observe(node);
            if (node.matches(scrollViewport)) break;
            node = node.parentElement;
        }
        node?.addEventListener("keydown", jumpToEdge);
        return () => {
            node?.removeEventListener("keydown", jumpToEdge);
            observer.disconnect();
            cancelAnimationFrame(frame);
            cleanup();
        };
    }, [store, listRef]);
    // Reconcile new row keys and offsets together before painting a live update.
    useLayoutEffect(() => {
        if (listRef.current) store.configure(count, getKey, listRef.current);
    }, [store, count, getKey, listRef]);
    const snapshot = useSyncExternalStore(
        store.subscribe,
        store.getSnapshot,
        store.getSnapshot
    );
    useLayoutEffect(() => {
        store.restore();
    }, [store, snapshot]);
    return children({ ...snapshot, measureElement: store.measureElement });
}
