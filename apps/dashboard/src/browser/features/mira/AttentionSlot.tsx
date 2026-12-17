import { Button, IconButton } from "@homelab/ui";
import { ChevronDown, ChevronLeft, ChevronRight } from "lucide-react";
import { useRef, useState } from "react";

import type { AttentionItem } from "./attention";
import { AttentionStrip } from "./AttentionStrip";

/** Up to this many items, each has a picture to switch to; more are stepped through. */
const PICTURES = 5;

/**
 * Everything that needs the operator, as one card on the composer's top edge: the most
 * urgent first, the others a click away, and the card folds to one line.
 * @returns The card, or nothing while nothing needs the operator.
 */
export function AttentionSlot({
    items,
    preferred,
}: {
    readonly items: readonly AttentionItem[];
    readonly preferred?: string | undefined;
}) {
    const [selected, setSelected] = useState(preferred);
    const [minimized, setMinimized] = useState(false);
    const expandButton = useRef<HTMLButtonElement>(null);
    const card = useRef<HTMLElement>(null);
    const queue = items.toSorted((a, b) => a.priority - b.priority);
    // An item that asks to come forward, such as a sign-in just started, opens the card
    // and is shown, once each time it asks.
    const expanding = queue
        .filter((entry) => entry.expand || entry.id === preferred)
        .map((entry) => entry.id);
    const [expanded, setExpanded] = useState(expanding);
    const fresh = expanding.find((id) => !expanded.includes(id));
    if (expanding.join(",") !== expanded.join(",")) {
        setExpanded(expanding);
        if (fresh) {
            setSelected(fresh);
            setMinimized(false);
        }
    }
    const index = Math.max(
        0,
        queue.findIndex((entry) => entry.id === selected)
    );
    const item = queue[index];
    if (!item) return null;
    function step(by: number) {
        setSelected(queue[(index + by + queue.length) % queue.length]?.id);
    }
    // Folding hides the card instead of unmounting it, so a half-written answer survives.
    return (
        <div className="@container/attention">
            {minimized && (
                <AttentionStrip
                    openRef={expandButton}
                    item={item}
                    more={queue.length - 1}
                    onExpand={(focus) => {
                        setMinimized(false);
                        if (focus)
                            requestAnimationFrame(() =>
                                card.current?.focus({ preventScroll: true })
                            );
                    }}
                />
            )}
            <section
                ref={card}
                tabIndex={-1}
                hidden={minimized}
                aria-label={item.title}
                className="border-b border-primary-700 bg-primary-800/40 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
            >
                <header className="flex min-h-11 items-center gap-2 ps-3 pe-1.5 pt-1.5">
                    {item.picture}
                    <h2
                        className="min-w-0 truncate text-sm font-semibold text-primary-50"
                        aria-live="polite"
                    >
                        {item.title}
                    </h2>
                    <div className="ms-auto flex min-w-0 items-center gap-0.5">
                        {queue.length > PICTURES && (
                            <div className="flex shrink-0 items-center gap-0.5 rounded-lg border border-primary-700 p-0.5">
                                <IconButton
                                    icon={ChevronLeft}
                                    label="Previous"
                                    className="size-8 min-h-0 sm:min-h-0 pointer-coarse:size-11"
                                    onClick={() => step(-1)}
                                />
                                <span
                                    className="px-1 text-xs text-primary-300 tabular-nums"
                                    aria-live="polite"
                                >
                                    {index + 1} of {queue.length}
                                </span>
                                <IconButton
                                    icon={ChevronRight}
                                    label="Next"
                                    className="size-8 min-h-0 sm:min-h-0 pointer-coarse:size-11"
                                    onClick={() => step(1)}
                                />
                            </div>
                        )}
                        {queue.length > 1 && queue.length <= PICTURES && (
                            <div className="flex min-w-0 items-center gap-0.5 overflow-x-auto rounded-lg border border-primary-700 p-0.5">
                                <span className="sr-only @min-[30rem]/attention:not-sr-only @min-[30rem]/attention:shrink-0 @min-[30rem]/attention:px-1.5 @min-[30rem]/attention:text-xs @min-[30rem]/attention:text-primary-400">
                                    {index + 1} of {queue.length}
                                </span>
                                {queue.map((entry) => (
                                    <button
                                        key={entry.id}
                                        type="button"
                                        aria-current={entry.id === item.id}
                                        aria-label={entry.title}
                                        title={entry.title}
                                        onClick={() => setSelected(entry.id)}
                                        className={`grid size-8 shrink-0 cursor-pointer place-items-center rounded-md transition-colors pointer-coarse:size-11 ${entry.id === item.id ? "bg-primary-600 ring-1 ring-accent-400/70" : "opacity-70 hover:bg-primary-700 hover:opacity-100"}`}
                                    >
                                        {entry.picture}
                                    </button>
                                ))}
                            </div>
                        )}
                        <IconButton
                            icon={ChevronDown}
                            label="Minimize"
                            aria-expanded={true}
                            onClick={() => {
                                setMinimized(true);
                                requestAnimationFrame(() =>
                                    expandButton.current?.focus({ preventScroll: true })
                                );
                            }}
                        />
                    </div>
                </header>
                {/* Every item's body stays mounted, so a half-written answer survives a
                        look at another item. It shows whole, with no scroll of its own:
                        the composer around it scrolls only when the slot outgrows the
                        chat. */}
                {queue.map((entry) =>
                    entry.body ? (
                        <div
                            key={entry.id}
                            hidden={entry.id !== item.id}
                            className="space-y-2.5 px-3 pt-1 pb-2.5"
                        >
                            {entry.body}
                        </div>
                    ) : null
                )}
                {item.actions.length > 0 && (
                    <footer className="flex flex-wrap justify-end gap-1.5 px-3 pb-2.5">
                        {item.actions.map((action, at) => (
                            <Button
                                key={action.label}
                                size="sm"
                                icon={action.icon}
                                variant={
                                    action.variant ??
                                    (at === item.actions.length - 1
                                        ? "primary"
                                        : "secondary")
                                }
                                busy={action.busy ?? false}
                                {...(action.busyLabel
                                    ? { busyLabel: action.busyLabel }
                                    : {})}
                                disabled={action.disabled ?? false}
                                onClick={action.onClick}
                            >
                                {action.label}
                            </Button>
                        ))}
                    </footer>
                )}
            </section>
        </div>
    );
}
