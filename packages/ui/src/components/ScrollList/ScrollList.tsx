import { type ReactNode, useRef } from "react";

import { useOverlayScrollbars } from "../../hooks/useOverlayScrollbars";
import { cn } from "../../lib/classNames";
import {
    type InfiniteScrollContinuation,
    InfiniteScrollTrigger,
} from "../InfiniteScrollTrigger/InfiniteScrollTrigger";
import { Virtualizer } from "../Virtualizer/Virtualizer";

/**
 * Window measured list items and fetch cursor pages near the end of the list.
 * @returns A keyboard-scrollable list of cards or events at their natural heights.
 */
export function ScrollList<T>({
    label,
    rows,
    getKey,
    renderItem,
    continuation,
    className,
    itemClassName,
    framed = false,
    fill = false,
    bounded = false,
}: {
    readonly label: string;
    readonly rows: readonly T[];
    readonly getKey: (row: T) => string;
    readonly renderItem: (row: T, index: number) => ReactNode;
    readonly continuation?: InfiniteScrollContinuation;
    readonly className?: string;
    readonly itemClassName?: string;
    readonly framed?: boolean;
    /** Take the height of the surrounding layout instead of a fixed share of the window. */
    readonly fill?: boolean;
    /** Give an embedded feed its own viewport outside section and dialog layouts. */
    readonly bounded?: boolean;
}) {
    const scrollRef = useRef<HTMLElement>(null);
    const listRef = useRef<HTMLUListElement>(null);
    const ownViewport = fill || bounded;
    useOverlayScrollbars(ownViewport ? scrollRef : null);
    if (
        !ownViewport &&
        rows.length === 0 &&
        !continuation?.hasMore &&
        !continuation?.error
    )
        return null;
    return (
        <div
            className={cn(
                "relative grid scroll-anchor-boundary shrink-0",
                fill && "h-full min-h-0 grid-rows-[minmax(0,1fr)]"
            )}
        >
            <section
                ref={scrollRef}
                aria-label={label}
                data-ui={ownViewport ? "list-body" : undefined}
                tabIndex={ownViewport ? 0 : undefined}
                className={cn(
                    "min-h-0 min-w-0 rounded-lg",
                    ownViewport &&
                        "overflow-auto focus-visible:outline-2 focus-visible:outline-accent-500",
                    framed &&
                        rows.length > 0 &&
                        "border border-primary-700 bg-surface-card",
                    className
                )}
            >
                <Virtualizer
                    count={rows.length}
                    listRef={listRef}
                    getKey={(index) => {
                        const row = rows[index];
                        return row === undefined ? String(index) : getKey(row);
                    }}
                >
                    {({ items, before, after, measureElement }) => (
                        <ul ref={listRef} className="[overflow-anchor:none]">
                            <li aria-hidden="true" style={{ height: before }} />
                            {items.map((item) => {
                                const row = rows[item.index];
                                return row === undefined ? null : (
                                    <li
                                        key={item.key}
                                        data-index={item.index}
                                        ref={measureElement}
                                        className={cn(
                                            !framed && "pb-3",
                                            framed &&
                                                item.index > 0 &&
                                                "border-t border-primary-700",
                                            itemClassName
                                        )}
                                    >
                                        {renderItem(row, item.index)}
                                    </li>
                                );
                            })}
                            <li
                                aria-hidden="true"
                                style={{
                                    height: after,
                                }}
                            />
                        </ul>
                    )}
                </Virtualizer>
                {continuation && (
                    <InfiniteScrollTrigger
                        {...(ownViewport ? { rootRef: scrollRef } : {})}
                        itemCount={rows.length}
                        {...continuation}
                    />
                )}
            </section>
        </div>
    );
}
