import { RotateCw } from "lucide-react";
import { type RefObject, useEffect, useEffectEvent, useRef } from "react";

import { scrollViewport } from "../../lib/scrollViewport";
import { ErrorNotice } from "../Alert/ErrorNotice";
import { Button } from "../Button/Button";

export interface InfiniteScrollContinuation {
    readonly hasMore: boolean;
    readonly loading: boolean;
    readonly refreshing?: boolean;
    readonly error?: unknown;
    readonly onLoadMore: () => void;
    readonly loadingLabel?: string;
    readonly retryLabel?: string;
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
    retryLabel = "Try again",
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
                {loading ? loadingLabel : null}
            </output>
            {!loading && error !== undefined && (
                <>
                    <ErrorNotice error={error} />
                    <Button
                        icon={RotateCw}
                        size="sm"
                        variant="secondary"
                        onClick={onLoadMore}
                    >
                        {retryLabel}
                    </Button>
                </>
            )}
        </div>
    );
}
