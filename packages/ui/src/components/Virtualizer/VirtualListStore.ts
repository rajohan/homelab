import { scrollViewport } from "../../lib/scrollViewport";

const windows = new WeakMap<HTMLElement, VirtualListStore>();

/** Mount a previously loaded row that has scrolled outside the current window.
 * @param prefix - Identifier shared by a list and its detail controls.
 * @param key - Stable row key, without the control prefix.
 */
export function revealListItem(prefix: string, key: string) {
    for (const list of document.querySelectorAll<HTMLElement>("[data-row-prefix]")) {
        if (
            list.dataset.rowPrefix === prefix &&
            list.clientWidth &&
            windows.get(list)?.reveal(key)
        )
            return;
    }
}

export interface VirtualSnapshot {
    readonly items: readonly { readonly key: string; readonly index: number }[];
    readonly before: number;
    readonly after: number;
}

const overscan = 6;
const estimate = 88;

// Prefix offsets include the trailing edge. Scrolling only searches for the
// two boundaries and never visits every loaded record.
function rowAt(offsets: readonly number[], y: number) {
    let low = 0,
        high = offsets.length - 1;
    while (low < high) {
        const mid = Math.floor((low + high) / 2);
        if (offsets[mid + 1]! <= y) low = mid + 1;
        else high = mid;
    }
    return low;
}

/** Shared variable-height window for tables and lists inside a scrolling surface. */
export class VirtualListStore {
    readonly #listeners = new Set<() => void>();
    readonly #heights = new Map<string, number>();
    readonly #rows = new Set<HTMLElement>();
    #observer?: ResizeObserver;
    #frame = 0;
    #pending: number | "end" | undefined;

    #keys: string[];
    #offsets: number[];
    #viewport: HTMLElement | null = null;
    #width = 0;
    #start = 0;
    #reading: { key: string; inset: number; end: boolean } | undefined;
    #snapshot: VirtualSnapshot;

    /** Prepare the first window before the viewport exists.
     * @param count - Number of loaded rows.
     * @param getKey - Stable identity lookup for each row.
     */
    constructor(count: number, getKey: (index: number) => string) {
        this.#keys = Array.from({ length: count }, (_, i) => getKey(i));
        this.#offsets = Array.from({ length: count + 1 }, (_, i) => i * estimate);
        this.#snapshot = { items: [], before: 0, after: 0 };
        this.#publish();
    }

    /** Read the immutable visible range.
     * @returns A stable snapshot until the visible range or spacers change.
     */
    getSnapshot = () => this.#snapshot;

    /** Subscribe to layout changes.
     * @param listener - Notification for a changed window.
     * @returns Listener cleanup.
     */
    subscribe = (listener: () => void): (() => void) => {
        this.#listeners.add(listener);
        return () => this.#listeners.delete(listener);
    };

    #publish = () => {
        const view = this.#viewport;
        if (view && !view.clientWidth) return;
        const height = view?.clientHeight ?? 520;
        const y =
            this.#pending === "end"
                ? Math.max(0, this.#offsets.at(-1)! - height)
                : (this.#pending ?? view?.scrollTop ?? 0) - this.#start;
        const index = rowAt(this.#offsets, y);
        const first = Math.max(0, index - overscan);
        const last = Math.min(
            this.#keys.length,
            rowAt(this.#offsets, y + height) + 1 + overscan
        );
        const before = this.#offsets[first]!;
        const after = this.#offsets.at(-1)! - this.#offsets[last]!;
        const key = this.#keys[index];
        if (view && this.#width === view.clientWidth && this.#pending === undefined) {
            this.#reading =
                key !== undefined && y > 0
                    ? {
                          key,
                          inset: y - this.#offsets[index]!,
                          end: view.scrollTop + height >= view.scrollHeight - 1,
                      }
                    : undefined;
        }
        const old = this.#snapshot;
        if (
            before === old.before &&
            after === old.after &&
            last - first === old.items.length &&
            old.items.every(
                (item, i) =>
                    item.index === first + i && item.key === this.#keys[item.index]
            )
        )
            return;
        const items = this.#keys
            .slice(first, last)
            .map((key, i) => ({ key, index: first + i }));
        this.#snapshot = { items, before, after };
        for (const listener of this.#listeners) listener();
    };

    #layout(changed: boolean, resized = false) {
        const view = this.#viewport;
        if (!view || !view.clientWidth) return;
        let expanded = false;
        for (const node of this.#rows) {
            const key = this.#keys[Number(node.dataset.index)];
            if (key === undefined || !node.isConnected) continue;
            const height = node.getBoundingClientRect().height;
            const previousHeight = this.#heights.get(key);
            if (height > 0 && height !== previousHeight) {
                // A disclosure adds content below its trigger. Pinning the bottom
                // here would skip straight past the beginning of that content.
                if (
                    this.#reading?.end &&
                    previousHeight !== undefined &&
                    height > previousHeight &&
                    node.querySelector('details[open], [aria-expanded="true"]')
                )
                    expanded = true;
                this.#heights.set(key, height);
                changed = true;
            }
        }
        if (changed) {
            const reading = this.#reading;
            const pinEnd =
                reading?.end &&
                !expanded &&
                (resized || this.#keys.length === this.#offsets.length - 1);
            let end = 0;
            this.#offsets = [0];
            for (const key of this.#keys) {
                end += this.#heights.get(key) ?? estimate;
                this.#offsets.push(end);
            }
            if (reading) {
                const i = this.#keys.indexOf(reading.key);
                if (i !== -1) {
                    const top = this.#start + this.#offsets[i]! + reading.inset;
                    this.#pending = pinEnd ? "end" : top;
                }
            }
        }
        const previous = this.#snapshot;
        this.#publish();
        if (previous === this.#snapshot) this.restore();
    }

    /** Bring a loaded item into the rendered window before a linked view returns focus.
     * @param key - Stable identity in the current sort and filter.
     * @returns Whether this list can reveal the requested row.
     */
    reveal(key: string): boolean {
        const view = this.#viewport;
        if (!view?.clientWidth) return false;
        const index = this.#keys.indexOf(key);
        if (index === -1) return false;
        if (!this.#snapshot.items.some((item) => item.key === key)) {
            const middle = (this.#offsets[index]! + this.#offsets[index + 1]!) / 2;
            this.#pending = Math.max(0, this.#start + middle - view.clientHeight / 2);
            this.#publish();
        }
        return true;
    }

    /** Apply scroll anchoring after React has committed the new spacer heights. */
    restore() {
        if (this.#pending === undefined || !this.#viewport) return;
        // The trailing gap and load indicator belong to the viewport, not the rows.
        this.#viewport.scrollTop =
            this.#pending === "end" ? this.#viewport.scrollHeight : this.#pending;
        this.#pending = undefined;
        this.#publish();
    }

    /** Observe mounted rows, deferring measurements beyond resize delivery.
     * @param list - The mounted list that owns the rendered window.
     * @returns Cleanup for observers and frame work.
     */
    mount(list: HTMLElement | null) {
        if (list) windows.set(list, this);
        this.#observer = new ResizeObserver(() => {
            if (!this.#frame)
                this.#frame = requestAnimationFrame(() => {
                    this.#frame = 0;
                    this.#layout(false);
                });
        });
        for (const node of this.#rows) this.#observer.observe(node);
        return () => {
            if (list) windows.delete(list);
            cancelAnimationFrame(this.#frame);
            this.#frame = 0;
            this.#observer?.disconnect();
            this.#viewport?.removeEventListener("scroll", this.#publish);
            this.#viewport = null;
        };
    }

    /** Reconcile a committed list, preserving the visible row across prepends and wrapping.
     * @param count - Current record count.
     * @param getKey - Stable identity of a record at the supplied index.
     * @param list - List or table body within the shared scroll owner.
     */
    configure(
        count: number,
        getKey: (index: number) => string,
        list: HTMLElement | null
    ) {
        if (!list) return;
        const view = list.closest<HTMLElement>(scrollViewport);
        // A full-width detail temporarily hides the original list. Measuring
        // it at zero would evict the very row that should regain focus.
        if (!view || !view.clientWidth) return;
        if (view !== this.#viewport) {
            this.#viewport?.removeEventListener("scroll", this.#publish);
            this.#viewport = view;
            view.addEventListener("scroll", this.#publish, { passive: true });
        }
        const resized = this.#width !== view.clientWidth;
        this.#width = view.clientWidth;
        this.#start =
            list.getBoundingClientRect().top -
            view.getBoundingClientRect().top -
            view.clientTop +
            view.scrollTop;
        const changed =
            count !== this.#keys.length || this.#keys.some((key, i) => key !== getKey(i));
        // A sort or explicit jump to the top takes precedence over a saved anchor.
        if (!resized && view.scrollTop <= this.#start) this.#reading = undefined;
        if (resized) this.#heights.clear();
        if (changed) {
            this.#keys = Array.from({ length: count }, (_, i) => getKey(i));
            const current = new Set(this.#keys);
            for (const key of this.#heights.keys())
                if (!current.has(key)) this.#heights.delete(key);
        }
        this.#layout(changed || resized, resized);
    }

    /** Track a mounted row by its current data-index.
     * @param node - Live list item or table row.
     * @returns React ref cleanup when the row leaves the rendered window.
     */
    measureElement = (node: Element | null) => {
        if (!(node instanceof HTMLElement)) return;
        this.#rows.add(node);
        this.#observer?.observe(node);
        return () => {
            this.#rows.delete(node);
            this.#observer?.unobserve(node);
        };
    };
}
