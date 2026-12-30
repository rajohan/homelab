import { type ReactNode, type RefObject, useRef, useState } from "react";

function intervalKey(key: string, index: number, count: number) {
    const page = Math.max(1, Math.round(count / 10));
    const positions: Readonly<Record<string, number>> = {
        Home: 0,
        End: count - 1,
        ArrowLeft: index - 1,
        ArrowDown: index - 1,
        ArrowRight: index + 1,
        ArrowUp: index + 1,
        PageDown: index - page,
        PageUp: index + page,
    };
    const next = positions[key];
    return typeof next === "number" ? Math.min(count - 1, Math.max(0, next)) : null;
}

type Activate = (index: number, lower: boolean) => void;
type Action =
    | { onSelect: (index: number | null) => void; onOpen?: Activate }
    | { onOpen: Activate; onSelect?: never };

/** Give a time series one tab stop and a fixed hit area per interval, even as its bars grow.
 * @param props - Chronological readings with a pinned selection, an action for either half of an interval, or both.
 * @returns A row of labelled buttons navigated by pointer, touch and keyboard.
 */
export function IntervalTrack<T>({
    items,
    label,
    className,
    selected,
    hovered,
    onPreview,
    onSelect,
    onOpen,
    describe,
    detailsId,
    children,
    ref,
}: {
    readonly items: readonly T[];
    readonly label: string;
    readonly className: string;
    readonly selected: number | null;
    readonly hovered: number | null;
    readonly onPreview: (index: number | null) => void;
    readonly describe: (item: T) => string;
    readonly detailsId?: string;
    readonly children: (item: T) => ReactNode;
    readonly ref?: RefObject<HTMLFieldSetElement | null>;
} & Action) {
    const local = useRef<HTMLFieldSetElement>(null);
    const track = ref ?? local;
    const [focus, setFocus] = useState<number>();
    const last = items.length - 1;
    const current = hovered ?? selected;
    const tab = Math.min(selected ?? focus ?? last, last);
    function intervalAt(x: number) {
        const rect = track.current!.getBoundingClientRect();
        return Math.max(
            0,
            Math.min(last, Math.floor(((x - rect.left) / rect.width) * items.length))
        );
    }
    function move(index: number) {
        const button = track.current?.elements.item(index);
        if (button instanceof HTMLButtonElement) button.focus({ preventScroll: true });
    }
    return (
        <fieldset
            ref={track}
            aria-label={label}
            className={"interval-track " + className}
            data-preview={hovered !== null || undefined}
            onPointerLeave={() => onPreview(null)}
            onPointerCancel={() => onPreview(null)}
        >
            {items.map((item, i) => (
                <button
                    key={i}
                    type="button"
                    aria-label={describe(item)}
                    aria-pressed={onSelect ? selected === i : undefined}
                    aria-expanded={onOpen && !onSelect ? selected === i : undefined}
                    aria-describedby={current === i ? detailsId : undefined}
                    data-current={current === i || undefined}
                    tabIndex={i === tab ? 0 : -1}
                    onFocus={(event) => {
                        setFocus(i);
                        if (event.currentTarget.matches(":focus-visible")) onPreview(i);
                    }}
                    onBlur={() => onPreview(null)}
                    onPointerEnter={(event) => {
                        if (event.pointerType === "mouse" && !event.buttons) onPreview(i);
                    }}
                    onPointerDown={(event) => {
                        if (event.isPrimary && event.button === 0)
                            event.currentTarget.setPointerCapture(event.pointerId);
                    }}
                    onPointerMove={(event) => {
                        if (
                            event.buttons === 1 &&
                            event.currentTarget.hasPointerCapture(event.pointerId)
                        )
                            onPreview(intervalAt(event.clientX));
                    }}
                    onClick={(event) => {
                        const target = event.detail ? intervalAt(event.clientX) : i;
                        if (target !== i) move(target);
                        setFocus(target);
                        onPreview(null);
                        if (onOpen) {
                            const box = event.currentTarget.getBoundingClientRect();
                            onOpen(
                                target,
                                event.detail > 0 &&
                                    event.clientY >= box.top + box.height / 2
                            );
                        } else if (onSelect) {
                            onSelect(selected === target && target === i ? null : target);
                        }
                    }}
                    onKeyDown={(event) => {
                        if (event.key === "Escape" && selected !== null && onSelect) {
                            event.preventDefault();
                            event.stopPropagation();
                            onSelect(null);
                            onPreview(null);
                            return;
                        }
                        const next = intervalKey(event.key, i, items.length);
                        if (next === null) return;
                        event.preventDefault();
                        move(next);
                        onPreview(next);
                        if (selected !== null) onSelect?.(next);
                    }}
                >
                    {children(item)}
                </button>
            ))}
        </fieldset>
    );
}
