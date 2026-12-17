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
    $getRoot,
    $getSelection,
    $isRangeSelection,
    $isTextNode,
    COMMAND_PRIORITY_CRITICAL,
    type RangeSelection,
} from "lexical";
import { CalendarDays, ListTodo, UsersRound } from "lucide-react";
import { type JSX, useContext, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { api } from "../../api/client";
import { AgentPicture } from "./AgentPicture";
import { type ChatAddressees, ChatAgentsContext } from "./chatAgents";
import { ChatCommandsContext } from "./chatCommands";
import { isReferenceProse } from "./editorReferences";
import { referenceCardPosition } from "./referenceCardPosition";
import { ReferenceSuggestionList } from "./ReferenceSuggestionList";
import { taskByNumber } from "./taskByNumber";
import { useReferenceQuery } from "./useReferenceQuery";

/** What completes after @: a date anywhere, and in the chat also an agent's name. */
const DATE_WORD = /^@(?:dat[eo]?|da|d)?$/iu;

/** Find the text a suggestion would replace.
 * @param chat - Whether @ also completes agents' names.
 * @returns Lexical's trigger for the reference menu.
 */
const triggerFor =
    (chat: boolean): TriggerFn =>
    (text) => {
        const s = $getSelection();
        if (!$isRangeSelection(s) || !s.isCollapsed()) return null;
        const node = s.anchor.getNode();
        if (
            !$isTextNode(node) ||
            !isReferenceProse(node) ||
            /(?:\bpr|\bpull\s+request)\s*#[\w-]*$/i.test(text)
        )
            return null;
        const m = (
            chat
                ? /(?:^|[\s([{])(#[\p{L}\p{N}_-]{0,65}|@[\p{L}\p{N}_-]{0,32}|\d{1,2}[./]\s*\d{1,2}[./]|\d{1,2}\.?\s+\p{L}{2,9})$/iu
                : /(?:^|[\s(])(#[\p{L}\p{N}_-]{0,65}|@(?:dat[eo]?|da|d)?|\d{1,2}[./]\s*\d{1,2}[./]|\d{1,2}\.?\s+\p{L}{2,9})$/iu
        ).exec(text);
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

interface Suggestion {
    readonly key: string;
    readonly title: string;
    readonly icon: JSX.Element;
}

/** The agents an @ in the chat can name, by what follows it.
 * @param part - The text after the last white space, starting with @.
 * @param addressees - Who the conversation lets a message name.
 * @returns Everyone in the conversation, Mira and the matching agents.
 */
function agentOptions(part: string, addressees: ChatAddressees): Suggestion[] {
    const term = part.slice(1).toLowerCase();
    return [
        {
            key: "@all",
            title: "@all · everyone in the channel",
            icon: <UsersRound aria-hidden size={16} />,
        },
        ...(addressees.mira
            ? [
                  {
                      key: "@Mira",
                      title: "@Mira",
                      icon: <AgentPicture agent="mira" size="xs" />,
                  },
              ]
            : []),
        ...addressees.agents.map((agent) => ({
            key: "@" + agent.name,
            title: "@" + agent.name + " · " + agent.role,
            icon: <AgentPicture agent={agent} size="xs" />,
        })),
    ].filter((option) => option.key.slice(1).toLowerCase().startsWith(term));
}

function dateOptions(part: string): Suggestion[] {
    if (!part || part.startsWith("#") || (part.startsWith("@") && !DATE_WORD.test(part)))
        return [];
    const today = new Date();
    const icon = <CalendarDays aria-hidden size={16} />;
    if (part.startsWith("@"))
        return ["Today", "Tomorrow"].map((label, index) => {
            const key = format(addDays(today, index), "dd.MM.yyyy");
            return { key, title: label + " · " + key, icon };
        });
    const year = today.getFullYear();
    return [year, year + 1].flatMap((y) => {
        const ref = markdownMentions(part + (/[./]$/.test(part) ? "" : " ") + y)[0];
        if (ref?.kind !== "day" || !isCalendarDay(ref.value)) return [];
        const key = ref.value.split("-").toReversed().join(".");
        return [{ key, title: key, icon }];
    });
}

/** Complete owned tasks by number or search text, insert explicit calendar dates and,
 * in the chat, name the agents a message addresses.
 * @returns Lexical's focus-preserving keyboard and pointer menu.
 */
export function ReferenceSuggestions() {
    const [editor] = useLexicalComposerContext();
    const agents = useContext(ChatAgentsContext);
    const commands = useContext(ChatCommandsContext);
    const trigger = triggerFor(agents !== null);
    const [query, setQuery] = useState<string | null>(null);
    const dismissed = useRef<{ text: string; caret: RangeSelection } | null>(null);
    const findMatch: TriggerFn = (text, instance) => {
        const selection = $getSelection();
        const node =
            $isRangeSelection(selection) && selection.isCollapsed()
                ? selection.anchor.getNode()
                : null;
        const slash =
            commands.length > 0 &&
            /^\/[a-z]*$/.test(text) &&
            $isTextNode(node) &&
            isReferenceProse(node) &&
            !node.getFormat() &&
            node.getParent()?.getType() === "paragraph" &&
            $getRoot().getTextContent() === text;
        const match = slash
            ? { leadOffset: 0, matchingString: text, replaceableString: text }
            : trigger(text, instance);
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
        queryFn: ({ signal }) => api.mira.tasks.list.query({ search }, { signal }),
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
    let items = [
        ...(agents && input.startsWith("@") ? agentOptions(input, agents) : []),
        ...dateOptions(input),
    ];
    if (input.startsWith("/"))
        items = commands
            .filter(({ key }) => key.startsWith(input))
            .map(({ key, label, icon: Icon }) => ({
                key,
                title: key + " · " + label,
                icon: <Icon aria-hidden size={16} />,
            }));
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
                icon: <ListTodo aria-hidden size={16} />,
            }));
    const options = items.map((item) =>
        Object.assign(new MenuOption(item.key), { title: item.title, icon: item.icon })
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
                // Named, as Lexical would infer a bare MenuOption without the text title.
                <LexicalTypeaheadMenuPlugin<(typeof options)[number]>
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
                        const run = commands.find(({ key }) => key === option.key)?.run;
                        if (node) {
                            node.setTextContent(run ? "" : option.key + " ");
                            node.selectEnd();
                        }
                        close();
                        if (node && run) queueMicrotask(run);
                    }}
                />
            )}
        </>
    );
}
