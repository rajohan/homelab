import { useEffectEvent, useLayoutEffect, useRef, useState } from "react";

const storageKey = "mira.chatPanePercent";
const defaultWidth = 40;

function savedWidth() {
    try {
        const value = Number(localStorage.getItem(storageKey));
        if (Number.isFinite(value) && value > 0 && value < 100) return value;
    } catch {
        /* The split still works without browser storage. */
    }
    return defaultWidth;
}

/** Resize the adjacent chat and browser panes with the pointer or keyboard.
 * @returns A focusable divider on layouts with two visible panes.
 */
export function ChatPaneDivider({
    controls,
    onResize,
}: {
    readonly controls: string;
    readonly onResize?: (finished: boolean) => void;
}) {
    const handle = useRef<HTMLDivElement>(null);
    const [width, setWidth] = useState(savedWidth);
    const [limits, setLimits] = useState({ min: 0, max: 100 });
    const drag = useRef<{ id: number; offset: number; start: number } | null>(null);
    const bounded = (value: number) => Math.max(limits.min, Math.min(limits.max, value));
    const actual = bounded(width);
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
            setLimits({
                min: Math.ceil((18 * rem * 100) / w),
                max: Math.floor(((w - 20 * rem - bar.offsetWidth) * 100) / w),
            });
        });
        observe.observe(parent);
        observe.observe(bar);
        return () => observe.disconnect();
    }, []);
    useLayoutEffect(() => {
        const parent = handle.current?.parentElement;
        parent?.style.setProperty("--chat-share", actual + "%");
        if (drag.current) onDrag();
        return () => {
            parent?.style.removeProperty("--chat-share");
        };
    }, [actual]);
    function commit(value: number) {
        const next = bounded(value);
        setWidth(next);
        try {
            localStorage.setItem(storageKey, String(next));
        } catch {
            /* Optional preference. */
        }
        // Measure the sibling after React has applied the final flex basis.
        if (onResize) requestAnimationFrame(() => onResize(true));
    }
    return (
        <div
            ref={handle}
            // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- A focusable window splitter is an adjustable ARIA separator.
            role="separator"
            tabIndex={0}
            aria-label="Chat width"
            aria-orientation="vertical"
            aria-controls={controls}
            aria-valuenow={actual}
            aria-valuemin={limits.min}
            aria-valuemax={limits.max}
            aria-valuetext={actual + "% chat width"}
            title="Resize chat · Double-click to reset"
            className="chat-split:flex relative z-10 m-0 hidden h-auto w-px shrink-0 cursor-col-resize touch-none items-center justify-center self-stretch border-0 bg-primary-700 outline-none select-none hover:bg-accent-400 focus-visible:bg-accent-400"
            onPointerDown={(event) => {
                if (event.button !== 0 || !event.isPrimary) return;
                const bar = event.currentTarget;
                drag.current = {
                    id: event.pointerId,
                    offset: event.clientX - bar.getBoundingClientRect().left,
                    start: actual,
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
                                    gesture.offset)) /
                                parent.clientWidth
                        )
                    )
                );
            }}
            onPointerUp={(event) => {
                if (drag.current?.id !== event.pointerId) return;
                const changed = drag.current.start !== actual;
                drag.current = null;
                if (changed) commit(actual);
                else onResize?.(true);
            }}
            onLostPointerCapture={() => {
                if (drag.current) commit(drag.current.start);
                drag.current = null;
            }}
            onDoubleClick={() => commit(defaultWidth)}
            onKeyDown={(event) => {
                const step = event.shiftKey ? 10 : 2;
                const next = {
                    ArrowLeft: actual - step,
                    ArrowRight: actual + step,
                    Home: limits.min,
                    End: limits.max,
                    Enter: defaultWidth,
                }[event.key];
                if (next === undefined) return;
                event.preventDefault();
                setWidth(bounded(next));
            }}
            onKeyUp={(event) => {
                if (
                    ["ArrowLeft", "ArrowRight", "Home", "End", "Enter"].includes(
                        event.key
                    )
                )
                    commit(actual);
            }}
        >
            {/* Keep the drag target on the chat side of the native page. */}
            <span
                aria-hidden="true"
                data-browser-cutout=""
                className="absolute inset-y-0 right-0 w-3"
            />
        </div>
    );
}
