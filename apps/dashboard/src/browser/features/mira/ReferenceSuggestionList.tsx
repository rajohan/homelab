import type { MenuOption, MenuRenderFn } from "@lexical/react/LexicalTypeaheadMenuPlugin";
import { useLayoutEffect, useRef } from "react";

type RenderArgs<T extends MenuOption> = Parameters<MenuRenderFn<T>>;

/** Render Lexical's choices in the persistent floating panel while editing keeps focus.
 * @returns The options owned by the editor's active listbox.
 */
export function ReferenceSuggestionList<
    T extends MenuOption & { readonly title: string },
>({
    anchor,
    options,
    selectedIndex,
    setHighlightedIndex,
    selectOptionAndCleanUp,
}: RenderArgs<T>[1] & { anchor: RenderArgs<T>[0] }) {
    const optionIds = options.map((_, index) => `typeahead-item-${index}`).join(" ");
    const list = useRef<HTMLUListElement>(null);
    useLayoutEffect(() => {
        const listbox = anchor.current;
        listbox?.setAttribute("aria-owns", optionIds);
        return () => listbox?.removeAttribute("aria-owns");
    }, [anchor, optionIds]);
    useLayoutEffect(() => {
        const panel = list.current?.parentElement;
        const option =
            selectedIndex === null ? null : list.current?.children[selectedIndex];
        if (!panel || !option) return;
        const row = option.getBoundingClientRect(),
            box = panel.getBoundingClientRect();
        panel.scrollTop +=
            Math.min(0, row.top - box.top) + Math.max(0, row.bottom - box.bottom);
    }, [selectedIndex]);
    return (
        <ul ref={list} role="presentation" className="mentions-menu">
            {options.map((option, index) => (
                <li key={option.key} role="none">
                    <button
                        type="button"
                        // eslint-disable-next-line jsx-a11y/prefer-tag-over-role -- Lexical's editable combobox owns these options; a native select would move focus.
                        role="option"
                        id={`typeahead-item-${index}`}
                        className="item w-full text-left"
                        // One line each: a long entry is cut short, and shown whole here.
                        title={option.title}
                        tabIndex={-1}
                        aria-selected={selectedIndex === index}
                        onMouseDown={(event) => event.preventDefault()}
                        onPointerMove={(event) => {
                            if (event.pointerType === "mouse") setHighlightedIndex(index);
                        }}
                        onClick={() => selectOptionAndCleanUp(option)}
                    >
                        {option.icon}
                        <span className="min-w-0 truncate">{option.title}</span>
                    </button>
                </li>
            ))}
        </ul>
    );
}
