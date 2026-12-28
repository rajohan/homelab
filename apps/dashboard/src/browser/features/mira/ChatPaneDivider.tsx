import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";

function savedWidth(storageKey: string) {
    try {
        const value = Number(localStorage.getItem(storageKey));
        if (Number.isFinite(value) && value > 0 && value < 100) return value;
    } catch {
        /* The split still works without browser storage. */
    }
    return null;
}

/** Resize the visible chat split, remembering each divider separately.
 * @param props - The pane on the left, its element ID and an optional workspace resize hook.
 * @returns A focusable divider on layouts with two visible panes.
 */
export function ChatPaneDivider({
    controls,
    pane = "chat",
    onResize,
}: {
    readonly controls: string;
    readonly pane?: "history" | "chat";
    readonly onResize?: (finished: boolean) => void;
}) {
    const history = pane === "history";
    const storageKey = history ? "mira.chatHistoryPercent" : "mira.chatPanePercent";
    const property = history ? "--history-share" : "--chat-share";
    const label = history ? "Chat history" : "Chat";
    const handle = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(() => savedWidth(storageKey));
    const [limits, setLimits] = useState({
        min: 0,
        max: 100,
        initial: history ? 24 : 40,
    });
    const drag = useRef<{ id: number; offset: number; start: number | null } | null>(
        null
    );
    const bounded = (value: number) => Math.max(limits.min, Math.min(limits.max, value));
    const actual = bounded(width ?? limits.initial);
    const onDrag = useEffectEvent(() => onResize?.(false));
    useLayoutEffect(() => {
        const bar = handle.current,
            parent = bar?.parentElement;
        if (!bar || !parent) return;
        const observe = new ResizeObserver(() => {
            const w = parent.clientWidth;
            if (!bar.offsetWidth || !w) return;
            const rem = Number(
                getComputedStyle(parent.ownerDocument.documentElement).fontSize.replace(
                    "px",
                    ""
                )
            );
            const unit = (rem * 100) / w;
            const remaining = 100 - (bar.offsetWidth * 100) / w;
            setLimits(
                history
                    ? {
                          min: 16 * unit,
                          max: Math.min(50, remaining - 30 * unit),
                          initial: Math.min(24, 20 * unit),
                      }
                    : {
                          min: Math.ceil(18 * unit),
                          max: Math.floor(remaining - 20 * unit),
                          initial: 40,
                      }
            );
        });
        observe.observe(parent);
        observe.observe(bar);
        return () => observe.disconnect();
    }, [history]);
    useLayoutEffect(() => {
        const parent = handle.current?.parentElement;
        if (width !== null) parent?.style.setProperty(property, actual + "%");
        if (drag.current) onDrag();
        return () => {
            parent?.style.removeProperty(property);
        };
    }, [actual, property, width]);
    function finish(value: number | null) {
        setWidth(value);
        // Measure the sibling after React has applied the final flex basis.
        if (onResize) requestAnimationFrame(() => onResize(true));
    }
    function commit(value: number | null) {
        finish(value);
        try {
            if (value === null) localStorage.removeItem(storageKey);
            else localStorage.setItem(storageKey, String(value));
        } catch {
            /* Optional preference. */
        }
    }
    return (
        <div
            ref={handle}
            // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- A focusable window splitter is an adjustable ARIA separator.
            role="separator"
            tabIndex={0}
            aria-label={label + " width"}
            aria-orientation="vertical"
            aria-controls={controls}
            aria-valuenow={actual}
            aria-valuemin={limits.min}
            aria-valuemax={limits.max}
            aria-valuetext={Math.round(actual) + "% " + label.toLowerCase() + " width"}
            title={"Resize " + label.toLowerCase() + " · Double-click to reset"}
            className={`chat-split:flex relative z-10 m-0 hidden h-auto w-px shrink-0 cursor-col-resize touch-none items-center justify-center self-stretch border-0 bg-primary-700 outline-none select-none hover:bg-accent-400 focus-visible:bg-accent-400 ${history ? "group-has-[[data-chat-side-pane]]/workspace:hidden" : ""}`}
            onPointerDown={(event) => {
                if (event.button !== 0 || !event.isPrimary) return;
                const bar = event.currentTarget;
                drag.current = {
                    id: event.pointerId,
                    offset: event.clientX - bar.getBoundingClientRect().left,
                    start: width,
                };
                bar.setPointerCapture(event.pointerId);
                bar.focus({ preventScroll: true });
                event.preventDefault();
            }}
            onPointerMove={(event) => {
                const gesture = drag.current,
                    parent = event.currentTarget.parentElement;
                if (!gesture || gesture.id !== event.pointerId || !parent) return;
                setWidth(
                    bounded(
                        Math.round(
                            (100 *
                                (event.clientX -
                                    parent.getBoundingClientRect().left -
                                    parent.clientLeft -
                                    gesture.offset)) /
                                parent.clientWidth
                        )
                    )
                );
            }}
            onPointerUp={(event) => {
                if (drag.current?.id !== event.pointerId) return;
                const changed = drag.current.start !== width;
                drag.current = null;
                if (changed) commit(actual);
                else finish(width);
            }}
            onLostPointerCapture={() => {
                if (drag.current) {
                    finish(drag.current.start);
                    drag.current = null;
                }
            }}
            onDoubleClick={() => commit(null)}
            onKeyDown={(event) => {
                if (event.key === "Enter") {
                    event.preventDefault();
                    commit(null);
                    return;
                }
                const step = event.shiftKey ? 10 : 2;
                const next = {
                    ArrowLeft: actual - step,
                    ArrowRight: actual + step,
                    Home: limits.min,
                    End: limits.max,
                }[event.key];
                if (next === undefined) return;
                event.preventDefault();
                setWidth(bounded(next));
            }}
            onKeyUp={(event) => {
                if (["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key))
                    commit(actual);
            }}
        >
            {/* Keep the grip over chat, clear of the history scrollbar and native browser. */}
            <span
                aria-hidden="true"
                data-browser-cutout=""
                className={`absolute inset-y-0 w-3 ${history ? "left-0" : "right-0"}`}
            />
        </div>
    );
}
