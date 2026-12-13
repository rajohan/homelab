import {
    elementScroll,
    observeElementOffset,
    observeElementRect,
    type VirtualItem,
    Virtualizer,
} from "@tanstack/virtual-core";

import { scrollViewport } from "../../lib/scrollViewport";

export interface VirtualSnapshot {
    readonly items: readonly VirtualItem[];
    readonly before: number;
    readonly after: number;
}

/**
 * Bridge TanStack's mutable virtualizer to immutable React external-store snapshots.
 * The React adapter still exposes mutable-instance reads during render:
 * https://github.com/TanStack/virtual/discussions/1196
 */
export class VirtualListStore {
    readonly #listeners = new Set<() => void>();
    readonly #virtualizer: Virtualizer<HTMLElement, Element>;
    #snapshot: VirtualSnapshot;
    #reading: number | "end" | undefined;

    /**
     * Prepare the shared layout engine without attaching browser observers during render.
     * @param count - The initial item count.
     * @param getKey - Stable identity lookup for each row.
     */
    constructor(count: number, getKey: (index: number) => string) {
        this.#virtualizer = new Virtualizer<HTMLElement, Element>({
            count,
            getItemKey: getKey,
            getScrollElement: () => null,
            estimateSize: () => 88,
            overscan: 6,
            initialRect: { height: 520, width: 960 },
            observeElementRect: (instance, notify) =>
                observeElementRect(instance, (rect) => {
                    const previous = instance.scrollRect;
                    if (
                        !previous?.width ||
                        !rect.width ||
                        previous.width === rect.width
                    ) {
                        notify(rect);
                        return;
                    }
                    // Old offscreen heights belong to the previous layout. Keep the
                    // reading position in the list that contains the viewport top.
                    const reading = this.#reading;
                    notify(rect);
                    instance.measure();
                    for (const node of instance.elementsCache.values()) {
                        if (node.isConnected)
                            instance.resizeItem(
                                instance.indexFromElement(node),
                                Math.round(node.getBoundingClientRect().height)
                            );
                    }
                    if (reading === "end") instance.scrollToEnd();
                    else if (reading !== undefined)
                        instance.scrollToIndex(reading, { align: "start" });
                }),
            observeElementOffset: (instance, notify) => {
                // Mounting another list must not reset a shared viewport.
                notify(instance.scrollElement?.scrollTop ?? 0, false);
                return observeElementOffset(instance, (offset, scrolling) => {
                    // A layout change may clamp scrollTop before resize delivery.
                    const viewport = instance.scrollElement;
                    notify(offset, scrolling);
                    if (!viewport || instance.scrollRect?.width !== viewport.offsetWidth)
                        return;
                    const start = instance.options.scrollMargin;
                    if (offset <= start || offset >= start + instance.getTotalSize()) {
                        this.#reading = undefined;
                    } else if (
                        offset + viewport.clientHeight >=
                        viewport.scrollHeight - 1
                    ) {
                        this.#reading = "end";
                    } else {
                        this.#reading = instance.getVirtualItemForOffset(offset)?.index;
                    }
                });
            },
            // Responsive row measurements update spacer sizes. Commit those changes
            // outside ResizeObserver delivery to avoid a same-frame layout feedback loop.
            useAnimationFrameWithResizeObserver: true,
            scrollToFn: elementScroll,
            onChange: () => this.#publish(),
        });
        this.#snapshot = this.#read();
    }

    #read(): VirtualSnapshot {
        const items = this.#virtualizer.getVirtualItems();
        const start = this.#virtualizer.options.scrollMargin;
        const end = start + this.#virtualizer.getTotalSize();
        return {
            items,
            before: Math.max(0, (items[0]?.start ?? start) - start),
            after: Math.max(0, end - (items.at(-1)?.end ?? start)),
        };
    }

    #publish(): void {
        const next = this.#read();
        if (
            next.items === this.#snapshot.items &&
            next.before === this.#snapshot.before &&
            next.after === this.#snapshot.after
        )
            return;
        this.#snapshot = next;
        for (const listener of this.#listeners) listener();
    }

    /**
     * Read the last published layout without mutating the engine.
     * @returns The cached snapshot, changing identity only when layout changes.
     */
    getSnapshot = (): VirtualSnapshot => this.#snapshot;

    /**
     * Subscribe React to visible-range or measurement changes.
     * @param listener - Callback requesting an external-store snapshot check.
     * @returns Listener cleanup.
     */
    subscribe = (listener: () => void): (() => void) => {
        this.#listeners.add(listener);
        return () => this.#listeners.delete(listener);
    };

    /**
     * Attach the core engine using the same lifecycle as TanStack's framework adapters.
     * @returns Observer cleanup for unmount or React strict-effect replay.
     */
    mount(): () => void {
        return this.#virtualizer._didMount();
    }

    /**
     * Apply committed row options and attach or update scroll observation.
     * @param count - The current number of rows.
     * @param getKey - Current row identity lookup.
     * @param list - The measured list body within the nearest scrolling surface.
     */
    configure(
        count: number,
        getKey: (index: number) => string,
        list: HTMLElement | null
    ): void {
        if (!list) return;
        const scrollElement = list.closest<HTMLElement>(scrollViewport);
        if (!scrollElement) return;
        const scrollMargin = Math.round(
            list.getBoundingClientRect().top -
                scrollElement.getBoundingClientRect().top -
                scrollElement.clientTop +
                scrollElement.scrollTop
        );
        this.#virtualizer.setOptions({
            ...this.#virtualizer.options,
            count,
            getItemKey: getKey,
            scrollMargin,
            // Preserve the visible key when polling prepends rows. At the top, show new arrivals.
            anchorTo: scrollElement.scrollTop > scrollMargin ? "end" : "start",
            getScrollElement: () => scrollElement,
        });
        this.#virtualizer._willUpdate();
        this.#publish();
    }

    /**
     * Measure a mounted row; its data-index attribute identifies the corresponding item.
     * @param element - The row element or null on unmount.
     */
    measureElement = (element: Element | null): void => {
        this.#virtualizer.measureElement(element);
    };
}
