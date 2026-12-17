import { useLayoutEffect, useRef, useState } from "react";

/** Keep an expanded row under the pointer when the previous detail closes above it.
 * @param initial - Row shown before the first interaction, if any.
 * @returns The open key and a toggle that only adjusts the closest scrolling list.
 */
export function useExpandedRow<T extends number | string>(initial?: T) {
    const [selected, setSelected] = useState<T | undefined>(initial);
    const anchor = useRef<{ button: HTMLButtonElement; top: number } | null>(null);
    useLayoutEffect(() => {
        const saved = anchor.current;
        anchor.current = null;
        if (selected === undefined || !saved?.button.isConnected) return;
        const { button, top } = saved;
        for (let parent = button.parentElement; parent; parent = parent.parentElement) {
            if (!/^(auto|scroll|overlay)$/.test(getComputedStyle(parent).overflowY))
                continue;
            parent.scrollTop += button.getBoundingClientRect().top - top;
            break;
        }
    }, [selected]);
    function toggle(key: T, button: HTMLButtonElement) {
        anchor.current = { button, top: button.getBoundingClientRect().top };
        setSelected(key === selected ? undefined : key);
    }
    return [selected, toggle] as const;
}
