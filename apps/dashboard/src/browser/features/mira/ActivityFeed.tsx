import { type InfiniteScrollContinuation, InfiniteScrollTrigger } from "@homelab/ui";
import {
    type ReactNode,
    type Ref,
    useImperativeHandle,
    useLayoutEffect,
    useRef,
} from "react";

import { chatActivityMaxHeight } from "./chatActivityStyles";

/** Follow live activity while preserving the reader's position when older rows arrive.
 * @returns A bounded activity viewport with shared infinite loading and a return action.
 */
export function ActivityFeed({
    children,
    continuation,
    count,
    selection,
    latest,
    onBehind,
}: {
    readonly latest: Ref<() => void>;
    readonly onBehind: (value: boolean) => void;
    readonly children: ReactNode;
    readonly continuation?: InfiniteScrollContinuation | undefined;
    readonly count: number;
    readonly selection?: string | undefined;
}) {
    const viewport = useRef<HTMLDivElement>(null);
    const body = useRef<HTMLDivElement>(null);
    const following = useRef(true);
    const anchor = useRef<{ height: number; top: number } | null>(null);
    useImperativeHandle(latest, () => () => {
        const node = viewport.current;
        if (!node) return;
        following.current = true;
        anchor.current = null;
        node.focus({ preventScroll: true });
        node.scrollTop = node.scrollHeight;
        onBehind(false);
    });
    useLayoutEffect(() => {
        if (!selection) return;
        const node = viewport.current;
        const item = node?.querySelector("[data-selected-activity]")?.closest("li");
        if (!node || !item) return;
        // Keep an expanded receipt readable without moving the chat or outer page.
        const row = item.getBoundingClientRect();
        const bounds = node.getBoundingClientRect();
        if (row.top < bounds.top || row.bottom > bounds.bottom) {
            node.scrollTop += Math.min(row.top - bounds.top, row.bottom - bounds.bottom);
        }
        following.current = node.scrollHeight - node.clientHeight - node.scrollTop < 2;
    }, [selection]);
    useLayoutEffect(() => {
        const node = viewport.current;
        if (!node) return;
        if (following.current) node.scrollTop = node.scrollHeight;
        else if (anchor.current && !continuation?.loading) {
            node.scrollTop =
                anchor.current.top + node.scrollHeight - anchor.current.height;
            anchor.current = null;
        }
    }, [children, continuation?.loading]);
    useLayoutEffect(() => {
        const node = viewport.current;
        if (!node || !body.current) return;
        const observer = new ResizeObserver(() => {
            if (following.current) node.scrollTop = node.scrollHeight;
        });
        observer.observe(node);
        observer.observe(body.current);
        return () => observer.disconnect();
    }, []);
    return (
        <div className="relative text-xs leading-5 text-primary-300">
            <section
                tabIndex={0}
                aria-label="Activity timeline"
                ref={viewport}
                className={`${chatActivityMaxHeight} relative overflow-y-auto overscroll-contain [overflow-anchor:none] focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300`}
                onScroll={(event) => {
                    const node = event.currentTarget;
                    following.current =
                        node.scrollHeight - node.clientHeight - node.scrollTop < 40;
                    if (following.current) anchor.current = null;
                    onBehind(!following.current);
                }}
            >
                <div ref={body} className="space-y-1 p-1">
                    {continuation && (
                        <InfiniteScrollTrigger
                            {...continuation}
                            rootRef={viewport}
                            itemCount={count}
                            loadingLabel="Loading earlier activity…"
                            onLoadMore={() => {
                                const node = viewport.current;
                                if (node && !following.current)
                                    anchor.current = {
                                        height: node.scrollHeight,
                                        top: node.scrollTop,
                                    };
                                continuation.onLoadMore();
                            }}
                        />
                    )}
                    {children}
                </div>
            </section>
        </div>
    );
}
