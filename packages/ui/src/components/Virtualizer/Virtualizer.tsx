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
        const cleanup = store.mount();
        attach();
        const observer = new ResizeObserver(attach);
        for (let node = listRef.current; node; node = node.parentElement) {
            observer.observe(node);
            if (node.matches(scrollViewport)) break;
        }
        return () => {
            observer.disconnect();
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
    return children({ ...snapshot, measureElement: store.measureElement });
}
