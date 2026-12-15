import { type RefObject, useEffect, useEffectEvent, useRef } from "react";

import { scrollViewport } from "../../lib/scrollViewport";
import { ErrorNotice } from "../Alert/ErrorNotice";
import { RetryNotice } from "../Alert/RetryNotice";

export interface InfiniteScrollContinuation {
    readonly hasMore: boolean;
    readonly loading: boolean;
    readonly refreshing?: boolean;
    readonly error?: unknown;
    readonly onLoadMore: () => void;
    readonly loadingLabel?: string;
}

/**
 * Request the next page near the end of a scroll container, with accessible manual retry.
 * @returns Continuation, loading or retry controls without hiding already loaded content.
 */
export function InfiniteScrollTrigger({
    rootRef,
    itemCount,
    hasMore,
    loading,
    refreshing = false,
    error,
    onLoadMore,
    loadingLabel = "Loading more…",
}: InfiniteScrollContinuation & {
    readonly rootRef?: RefObject<HTMLElement | null>;
    readonly itemCount: number;
}) {
    const sentinel = useRef<HTMLDivElement>(null);
    const load = useEffectEvent(onLoadMore);
    useEffect(() => {
        const Observer =
            sentinel.current?.ownerDocument.defaultView?.IntersectionObserver;
        if (!sentinel.current || !hasMore || loading || refreshing || error || !Observer)
            return;
        const request = { sent: false };
        const observer = new Observer(
            (entries) => {
                if (!request.sent && entries.some((entry) => entry.isIntersecting)) {
                    request.sent = true;
                    load();
                }
            },
            {
                root: rootRef?.current ?? sentinel.current.closest(scrollViewport),
                rootMargin: "200px 0px",
            }
        );
        observer.observe(sentinel.current);
        return () => observer.disconnect();
    }, [rootRef, hasMore, loading, refreshing, error, itemCount]);
    if (!hasMore && !error) return null;
    return (
        <div ref={sentinel} className="min-h-px min-w-0 space-y-2">
            <output className="block text-sm leading-6 wrap-anywhere text-primary-400 empty:hidden">
                {loading && !error ? loadingLabel : null}
            </output>
            {error !== undefined && error !== null && (
                <RetryNotice busy={refreshing || loading} onRetry={onLoadMore}>
                    <ErrorNotice error={error} />
                </RetryNotice>
            )}
        </div>
    );
}
