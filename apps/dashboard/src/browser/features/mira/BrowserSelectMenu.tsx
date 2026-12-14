import { useEffect, useRef } from "react";

import type { BrowserStreamMenu } from "./browserStream";

/** List the choices of a page's drop-down, which the picture of the page cannot show.
 * @returns The choices at the place the operator clicked.
 */
export function BrowserSelectMenu({
    menu,
    choose,
}: {
    readonly menu: BrowserStreamMenu;
    readonly choose: (index: number | null) => void;
}) {
    const list = useRef<HTMLUListElement>(null);
    const close = useRef(choose);
    useEffect(() => {
        close.current = choose;
    });
    useEffect(() => {
        const element = list.current;
        if (!element) return;
        // A selected choice that is disabled takes no focus: the first enabled one does.
        const selected =
            element.querySelector<HTMLElement>("button[data-current]:enabled") ??
            element.querySelector<HTMLElement>("button:enabled");
        (selected ?? element).focus({ preventScroll: true });
        if (selected)
            element.scrollTop =
                selected.offsetTop -
                Math.max(0, (element.clientHeight - selected.offsetHeight) / 2);
        const key = (event: KeyboardEvent) => {
            if (event.key === "Escape") {
                event.stopPropagation();
                close.current(null);
                return;
            }
            // The arrow keys walk the choices as in a list of the browser's own.
            const choices = [
                ...element.querySelectorAll<HTMLButtonElement>("button:enabled"),
            ];
            const at = choices.indexOf(document.activeElement as HTMLButtonElement);
            const steps: Record<string, number> = {
                ArrowDown: Math.min(at + 1, choices.length - 1),
                ArrowUp: Math.max(at - 1, 0),
                Home: 0,
                End: choices.length - 1,
            };
            const next = choices[steps[event.key] ?? -1];
            if (!next) return;
            event.preventDefault();
            event.stopPropagation();
            next.focus();
        };
        element.addEventListener("keydown", key);
        return () => element.removeEventListener("keydown", key);
    }, []);
    const current = menu.selected < 0 ? 0 : menu.selected;
    return (
        <>
            <button
                type="button"
                aria-label="Close the list"
                tabIndex={-1}
                className="pointer-events-auto absolute inset-0 z-20 cursor-default"
                onClick={() => choose(null)}
            />
            <ul
                ref={list}
                aria-label="Choices"
                tabIndex={-1}
                data-browser-overlay=""
                className="pointer-events-auto absolute z-30 max-h-1/2 w-80 max-w-full overflow-y-auto overscroll-contain rounded-md border border-primary-700 bg-surface-panel py-1 text-sm shadow-xl shadow-black/40"
                style={{
                    left: `clamp(0px, ${menu.x * 100}%, 100% - 20rem)`,
                    top: `clamp(0px, ${menu.y * 100}%, 50%)`,
                }}
            >
                {menu.options.map((option, index) => (
                    <li
                        // The page's own order identifies a choice; labels may repeat.
                        key={index}
                    >
                        {option.group !== null &&
                            option.group !== menu.options[index - 1]?.group && (
                                <span className="block px-3 pt-1.5 pb-0.5 text-xs font-medium wrap-anywhere text-primary-400">
                                    {option.group}
                                </span>
                            )}
                        <button
                            type="button"
                            disabled={option.disabled}
                            aria-current={index === menu.selected}
                            data-current={index === current ? "" : undefined}
                            className={`block w-full px-3 py-1.5 text-left wrap-anywhere text-primary-100 hover:bg-primary-800 focus-visible:bg-primary-800 focus-visible:outline-none disabled:text-primary-500 ${index === menu.selected ? "font-medium text-accent-300" : ""} ${option.group ? "pl-6" : ""}`}
                            onClick={() => choose(index)}
                        >
                            {option.label.trim() ? option.label : <em>Blank option</em>}
                        </button>
                    </li>
                ))}
            </ul>
        </>
    );
}
