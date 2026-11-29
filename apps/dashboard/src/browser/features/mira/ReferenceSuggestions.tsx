import { size, useFloating } from "@floating-ui/react";
import { isCalendarDay, markdownMentions } from "@homelab/markdown/mentions";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import {
    LexicalTypeaheadMenuPlugin,
    MenuOption,
    type TriggerFn,
} from "@lexical/react/LexicalTypeaheadMenuPlugin";
import { useQuery } from "@tanstack/react-query";
import { addDays, format } from "date-fns";
import {
    $getSelection,
    $isRangeSelection,
    $isTextNode,
    COMMAND_PRIORITY_CRITICAL,
    type RangeSelection,
} from "lexical";
import { CalendarDays, ListTodo } from "lucide-react";
import { useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { api } from "../../api/client";
import { isReferenceProse } from "./editorReferences";
import { referenceCardPosition } from "./referenceCardPosition";
import { ReferenceSuggestionList } from "./ReferenceSuggestionList";
import { taskByNumber } from "./taskByNumber";
import { useReferenceQuery } from "./useReferenceQuery";

const trigger: TriggerFn = (text) => {
    const s = $getSelection();
    if (!$isRangeSelection(s) || !s.isCollapsed()) return null;
    const node = s.anchor.getNode();
    if (
        !$isTextNode(node) ||
        !isReferenceProse(node) ||
        /(?:\bpr|\bpull\s+request)\s*#[\w-]*$/i.test(text)
    )
        return null;
    const m =
        /(?:^|[\s(])(#[\p{L}\p{N}_-]{0,65}|@(?:dat[eo]?|da|d)?|\d{1,2}[./]\s*\d{1,2}[./]|\d{1,2}\.?\s+\p{L}{2,9})$/iu.exec(
            text
        );
    if (!m?.[1]) return null;
    return {
        leadOffset: text.length - m[1].length,
        matchingString: m[1],
        replaceableString: m[1],
    };
};

const suggestionPosition = {
    ...referenceCardPosition,
    middleware: [
        ...referenceCardPosition.middleware,
        size({
            padding: 8,
            apply({ availableHeight, elements }) {
                elements.floating.style.setProperty(
                    "--suggestion-room",
                    `${Math.max(0, availableHeight)}px`
                );
            },
        }),
    ],
};

function dateOptions(part: string) {
    if (!part || part.startsWith("#")) return [];
    const today = new Date();
    if (part.startsWith("@"))
        return ["Today", "Tomorrow"].map((label, index) => {
            const key = format(addDays(today, index), "dd.MM.yyyy");
            return { key, title: label + " · " + key };
        });
    const year = today.getFullYear();
    return [year, year + 1].flatMap((y) => {
        const ref = markdownMentions(part + (/[./]$/.test(part) ? "" : " ") + y)[0];
        if (ref?.kind !== "day" || !isCalendarDay(ref.value)) return [];
        const key = ref.value.split("-").toReversed().join(".");
        return [{ key, title: key }];
    });
}

/** Complete owned tasks by number or search text and insert explicit calendar dates.
 * @returns Lexical's focus-preserving keyboard and pointer menu.
 */
export function ReferenceSuggestions() {
    const [editor] = useLexicalComposerContext();
    const [query, setQuery] = useState<string | null>(null);
    const dismissed = useRef<{ text: string; caret: RangeSelection } | null>(null);
    const findMatch: TriggerFn = (text, instance) => {
        const match = trigger(text, instance);
        if (
            match &&
            dismissed.current?.text === match.matchingString &&
            dismissed.current.caret.is($getSelection())
        )
            return null;
        dismissed.current = null;
        return match;
    };
    const [root, setRoot] = useState<HTMLElement | null>(null);
    const [panel, setPanel] = useState<HTMLDivElement | null>(null);
    const [anchorParent, setAnchorParent] = useState<HTMLDivElement | null>(null);
    useLayoutEffect(() => editor.registerRootListener(setRoot), [editor]);
    const input = query ?? "";
    const task = input.startsWith("#");
    const term = task ? input.slice(1) : "";
    const settled = useReferenceQuery(term);
    const numeric = /^\d+$/.test(settled);
    const search = numeric ? "" : settled;
    const matches = useQuery({
        queryKey: ["operations", "mira", "task-suggestions", search],
        queryFn: ({ signal }) =>
            api.mira.tasks.list.query({ search, archived: false }, { signal }),
        enabled: task && settled === term,
        staleTime: 15_000,
    });
    const exact = useQuery({
        ...taskByNumber(Number(settled)),
        enabled: task && numeric && settled === term && /^[1-9]\d{0,9}$/.test(settled),
    });
    const rows = [
        ...(numeric && exact.data ? [exact.data] : []),
        ...(matches.data?.rows ?? []),
    ];
    let items = dateOptions(input);
    if (task && settled === term)
        items = rows
            .filter(
                (row, i) =>
                    rows.findIndex((r) => r.number === row.number) === i &&
                    (!numeric || String(row.number).startsWith(term))
            )
            .slice(0, 6)
            .map((row) => ({
                key: "#" + row.number,
                title: "#" + row.number + " · " + row.title,
            }));
    const options = items.map((item) =>
        Object.assign(new MenuOption(item.key), {
            title: item.title,
            icon: task ? (
                <ListTodo aria-hidden size={16} />
            ) : (
                <CalendarDays aria-hidden size={16} />
            ),
        })
    );
    const visible = options.length > 0 && query !== null;
    const { floatingStyles, isPositioned, refs, update } = useFloating({
        ...suggestionPosition,
        open: visible,
        elements: { floating: panel },
    });
    useLayoutEffect(() => {
        if (!visible || !root) return;
        const doc = root.ownerDocument;
        refs.setPositionReference({
            contextElement: root,
            getBoundingClientRect() {
                const selection = doc.getSelection();
                if (selection?.rangeCount && root.contains(selection.focusNode))
                    return selection.getRangeAt(0).getBoundingClientRect();
                return root.getBoundingClientRect();
            },
        });
        doc.addEventListener("selectionchange", update);
        root.addEventListener("scroll", update);
        return () => {
            doc.removeEventListener("selectionchange", update);
            root.removeEventListener("scroll", update);
            refs.setPositionReference(null);
        };
    }, [refs, root, update, visible]);
    if (!root) return null;
    return (
        <>
            {createPortal(
                <>
                    <div
                        ref={setAnchorParent}
                        className="pointer-events-none fixed top-0 left-0 size-0 overflow-clip"
                    />
                    <div
                        ref={setPanel}
                        className="markdown-reference-menu"
                        style={{
                            ...floatingStyles,
                            visibility: visible && isPositioned ? "visible" : "hidden",
                        }}
                    />
                </>,
                root.closest('[data-ui="dialog-panel"], dialog') ??
                    root.ownerDocument.body
            )}
            {panel && anchorParent && (
                <LexicalTypeaheadMenuPlugin
                    options={options}
                    triggerFn={findMatch}
                    onQueryChange={setQuery}
                    onClose={() => {
                        const caret = editor.getEditorState().read($getSelection);
                        dismissed.current =
                            query && $isRangeSelection(caret)
                                ? { text: query, caret }
                                : null;
                        setQuery(null);
                    }}
                    preselectFirstItem={false}
                    commandPriority={COMMAND_PRIORITY_CRITICAL}
                    parent={anchorParent}
                    {...(options.length > 0
                        ? {
                              menuRenderFn: (anchor, props) =>
                                  createPortal(
                                      <ReferenceSuggestionList
                                          anchor={anchor}
                                          {...props}
                                      />,
                                      panel
                                  ),
                          }
                        : {})}
                    onSelectOption={(option, node, close) => {
                        if (node) {
                            node.setTextContent(option.key + " ");
                            node.selectEnd();
                        }
                        close();
                    }}
                />
            )}
        </>
    );
}
