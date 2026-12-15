import { Button, IconButton, Popover } from "@homelab/ui";
import { Check, ChevronDown, ListFilter } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";

import { ATTENTION_PRIORITY, type AttentionItem } from "./attention";
import { AttentionStrip } from "./AttentionStrip";

/** Show one request above the composer. Open the list to switch without losing a draft.
 * @param props.items - Pending questions, reviews and operational messages.
 * @param props.preferred - A request opened from Overview or Activity.
 * @returns The shared request panel or nothing when the queue is empty.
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
    const linked = item?.id === preferred ? preferred : undefined;
    useLayoutEffect(() => {
        const target = card.current;
        if (!target || !linked || target.hidden) return;
        target.focus({ preventScroll: true });
    }, [linked]);
    if (!item) return null;
    // Folding hides the card instead of unmounting it, so a half-written answer survives.
    return (
        <div
            data-request={
                item.priority === ATTENTION_PRIORITY.approval ? "approval" : "message"
            }
            className="@container/attention overflow-hidden rounded-2xl border border-white/10 bg-surface-card"
        >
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
                className="focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
            >
                <header className="flex min-h-11 flex-wrap items-center gap-x-2 gap-y-1 ps-3 pe-1.5 pt-1.5">
                    {item.picture}
                    <h2
                        className="min-w-0 flex-[1_1_8rem] text-sm font-semibold wrap-anywhere text-primary-50"
                        aria-live="polite"
                    >
                        {item.title}
                    </h2>
                    <div className="ms-auto flex max-w-full min-w-0 items-center gap-0.5">
                        {queue.length > 1 && (
                            <Popover
                                focus
                                triggerStyle="label"
                                layout="feed"
                                triggerClassName="gap-1.5 rounded-xl bg-white/5 px-2 text-xs tabular-nums"
                                label={`Switch request, ${index + 1} of ${queue.length}`}
                                trigger={
                                    <>
                                        <ListFilter size={15} aria-hidden="true" />
                                        {index + 1} / {queue.length}
                                    </>
                                }
                                panelClassName="w-[min(23rem,calc(100vw-1rem))] rounded-2xl"
                            >
                                {({ close }) => (
                                    <ul
                                        aria-label="Pending requests"
                                        className="min-h-0 divide-y divide-white/8 overflow-y-auto overscroll-contain"
                                    >
                                        {queue.map((entry) => (
                                            <li key={entry.id}>
                                                <button
                                                    type="button"
                                                    aria-current={entry.id === item.id}
                                                    className="flex min-h-11 w-full cursor-pointer items-start gap-2.5 px-3 py-2.5 text-left hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-current:bg-accent-400/10"
                                                    onClick={() => {
                                                        close();
                                                        setSelected(entry.id);
                                                    }}
                                                >
                                                    {entry.picture}
                                                    <span className="grid min-w-0 flex-1 gap-0.5 wrap-anywhere">
                                                        <span className="text-sm font-medium">
                                                            {entry.title}
                                                        </span>
                                                        {entry.line && (
                                                            <span className="line-clamp-2 text-xs text-primary-300">
                                                                {entry.line}
                                                            </span>
                                                        )}
                                                    </span>
                                                    {entry.id === item.id && (
                                                        <Check
                                                            size={16}
                                                            aria-hidden="true"
                                                            className="mt-0.5 shrink-0 text-accent-300"
                                                        />
                                                    )}
                                                </button>
                                            </li>
                                        ))}
                                    </ul>
                                )}
                            </Popover>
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
