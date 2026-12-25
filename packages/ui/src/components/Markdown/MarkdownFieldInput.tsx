import { $convertFromMarkdownString, $convertToMarkdownString } from "@lexical/mdast";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { ContentEditable } from "@lexical/react/LexicalContentEditable";
import {
    $createParagraphNode,
    $getNodeByKey,
    $getRoot,
    $getSelection,
    $isParagraphNode,
    $isRangeSelection,
    $setSelection,
    CLEAR_HISTORY_COMMAND,
    COMMAND_PRIORITY_CRITICAL,
    KEY_TAB_COMMAND,
    type RangeSelection,
    SKIP_DOM_SELECTION_TAG,
} from "lexical";
import {
    type ReactNode,
    type Ref,
    useEffectEvent,
    useId,
    useImperativeHandle,
    useLayoutEffect,
    useRef,
} from "react";

import { cn } from "../../lib/classNames";
import { usesNativeTouchScroll } from "../../lib/usesNativeTouchScroll";
import { fieldAppearance } from "../Input/inputStyles";
import { MarkdownCodeLanguage } from "./MarkdownCodeLanguage";
import { markdownContentStyles } from "./markdownContentStyles";
import { registerFieldScroll } from "./markdownFieldScroll";
import { registerMarkdownKeys } from "./markdownKeyboard";
import { MarkdownToolbar } from "./MarkdownToolbar";
import { useEditorFrame } from "./useEditorFrame";

export interface MarkdownFieldHandle {
    /** Focus the editor without inserting text or discarding the draft. */
    readonly focus: () => void;
    readonly insertText: (text: string) => void;
}

export interface MarkdownFieldProps {
    readonly ref?: Ref<MarkdownFieldHandle>;
    /** Application-specific tools mounted inside the enabled Lexical editor. */
    readonly editorPlugin?: ReactNode;
    readonly label: string;
    readonly value: string;
    readonly onChange: (value: string) => void;
    readonly placeholder?: string;
    readonly disabled?: boolean;
    readonly chat?: boolean;
    readonly focusOnOpen?: boolean;
    readonly canSubmitOnEnter?: boolean;
    readonly maxLength: number;
    readonly required?: boolean;
    /** Text offered while the field is empty: shown in place of the placeholder,
     * announced to screen readers, and taken with Tab or Space. */
    readonly suggestion?: string | undefined;
}

/** Bind a Markdown string to the current Lexical editor while preserving selection across React renders.
 * @returns A labelled editable region and its length feedback.
 */
export function MarkdownFieldInput({
    ref,
    editorPlugin,
    label,
    value,
    onChange,
    placeholder,
    disabled = false,
    chat = false,
    focusOnOpen = false,
    canSubmitOnEnter = false,
    maxLength,
    required = false,
    suggestion,
}: MarkdownFieldProps) {
    const [editor] = useLexicalComposerContext();
    const surface = useRef<HTMLDivElement>(null);
    const nativeChat = chat && usesNativeTouchScroll();
    useEditorFrame(surface);
    useLayoutEffect(
        () => (nativeChat ? registerFieldScroll(editor) : undefined),
        [editor, nativeChat]
    );
    const lastValue = useRef<string | undefined>(undefined);
    const caret = useRef<RangeSelection | null>(null);
    const submit = useEffectEvent(() => {
        const form = editor.getRootElement()?.closest("form");
        if (!canSubmitOnEnter || !form) return false;
        form.requestSubmit();
        return true;
    });
    useLayoutEffect(
        () => registerMarkdownKeys(editor, chat, () => submit()),
        [editor, chat]
    );
    const offered = suggestion && !value ? suggestion : undefined;
    const hint = useId();
    const suggestionId = offered ? hint : undefined;
    const error = useId();
    const excess = value.length - maxLength;
    // A suggestion that ends its own sentence gets no second full stop.
    const description =
        offered &&
        `Suggested message: ${offered}${/[.!?…]$/u.test(offered) ? "" : "."} Press Tab or Space to use it.`;
    // The suggestion takes the pointer only so that a long one scrolls. A press on its
    // text goes to the field, as on an ordinary placeholder; one on its scrollbar scrolls.
    const pressThrough = (box: HTMLSpanElement | null) => {
        if (!box) return;
        const focus = (event: MouseEvent) => {
            if (event.offsetX >= box.clientWidth) return;
            event.preventDefault();
            editor.focus();
        };
        // The editor's context menu listens on its root, which the suggestion covers.
        const menu = (event: MouseEvent) => {
            const root = editor.getRootElement();
            if (!root || event.offsetX >= box.clientWidth) return;
            event.stopPropagation();
            const copy =
                event instanceof PointerEvent
                    ? new PointerEvent("contextmenu", event)
                    : new MouseEvent("contextmenu", event);
            if (!root.dispatchEvent(copy)) event.preventDefault();
        };
        box.addEventListener("mousedown", focus);
        box.addEventListener("contextmenu", menu);
        return () => {
            box.removeEventListener("mousedown", focus);
            box.removeEventListener("contextmenu", menu);
        };
    };
    const offer = useEffectEvent(() => offered);
    useLayoutEffect(() => {
        function accept(event: KeyboardEvent | InputEvent) {
            const text = offer();
            const root = $getRoot();
            const only = root.getFirstChild();
            if (
                !text ||
                !editor.isEditable() ||
                editor.isComposing() ||
                root.getChildrenSize() > 1 ||
                (only && !($isParagraphNode(only) && only.isEmpty()))
            )
                return false;
            event.preventDefault();
            if (!only) root.append($createParagraphNode());
            root.selectEnd().insertText(text);
            return true;
        }
        const unregister = editor.registerCommand(
            KEY_TAB_COMMAND,
            (event) =>
                !event.shiftKey &&
                !event.altKey &&
                !event.ctrlKey &&
                !event.metaKey &&
                accept(event),
            COMMAND_PRIORITY_CRITICAL
        );
        // Virtual keyboards may send beforeinput without a usable keydown.
        function space(event: InputEvent) {
            if (
                event.inputType !== "insertText" ||
                event.data !== " " ||
                event.isComposing ||
                !event.cancelable ||
                event.defaultPrevented ||
                !offer()
            )
                return;
            editor.update(() => {
                if (accept(event)) event.stopImmediatePropagation();
            });
        }
        const detach = editor.registerRootListener((root, previous) => {
            previous?.removeEventListener("beforeinput", space, true);
            root?.addEventListener("beforeinput", space, true);
        });
        return () => {
            unregister();
            detach();
        };
    }, [editor]);
    const valid = useEffectEvent(
        () => value.length <= maxLength && (!required || Boolean(value.trim()))
    );
    useLayoutEffect(() => {
        const el = editor.getRootElement(),
            form = el?.closest("form");
        const guard = (event: SubmitEvent) => {
            if (editor.isEditable() && !valid()) {
                event.preventDefault();
                event.stopImmediatePropagation();
                el?.focus();
            }
        };
        form?.addEventListener("submit", guard, true);
        return () => form?.removeEventListener("submit", guard, true);
    }, [editor]);
    const publish = useEffectEvent(onChange);
    useLayoutEffect(() => {
        editor.setEditable(!disabled);
    }, [editor, disabled]);
    useLayoutEffect(() => {
        if (lastValue.current === value) return;
        lastValue.current = value;
        caret.current = null;
        editor.update(() => $convertFromMarkdownString(value), {
            discrete: true,
            tag: ["markdown-load", SKIP_DOM_SELECTION_TAG],
        });
        editor.dispatchCommand(CLEAR_HISTORY_COMMAND, undefined);
    }, [editor, value]);
    useLayoutEffect(
        () =>
            editor.registerUpdateListener(
                ({ editorState, dirtyElements, dirtyLeaves, tags }) => {
                    editorState.read(() => {
                        const selection = $getSelection();
                        if ($isRangeSelection(selection))
                            caret.current = selection.clone();
                    });
                    if (
                        tags.has("markdown-load") ||
                        (dirtyElements.size === 0 && dirtyLeaves.size === 0)
                    )
                        return;
                    const markdown = editorState
                        .read(() => $convertToMarkdownString(), { editor })
                        .replace(/\n$/, "");
                    if (markdown !== lastValue.current) {
                        lastValue.current = markdown;
                        publish(markdown);
                    }
                }
            ),
        [editor]
    );
    useImperativeHandle(
        ref,
        () => ({
            focus: () => editor.focus(),
            insertText(text) {
                if (!editor.isEditable()) return;
                editor.update(
                    () => {
                        let selection = $getSelection();
                        if (!$isRangeSelection(selection)) {
                            const saved = caret.current?.clone();
                            if (
                                saved &&
                                $getNodeByKey(saved.anchor.key) &&
                                $getNodeByKey(saved.focus.key)
                            ) {
                                $setSelection(saved);
                                selection = saved;
                            } else selection = $getRoot().selectEnd();
                        }
                        if ($isRangeSelection(selection)) selection.insertText(text);
                    },
                    { discrete: true }
                );
                editor.focus();
            },
        }),
        [editor]
    );
    return (
        <div
            ref={nativeChat ? undefined : surface}
            data-editor-frame={!chat || undefined}
            className={cn(
                "markdown-editor min-w-0 scroll-mt-(--field-scroll-margin)",
                !chat &&
                    "rounded-lg border border-primary-600 bg-surface-field focus-within:border-accent-400"
            )}
        >
            <MarkdownToolbar label={label} disabled={disabled} chat={chat} />
            <div
                className="markdown-field-frame relative min-w-0"
                data-chat-input={(chat && !offered) || undefined}
            >
                <ContentEditable
                    data-autofocus={focusOnOpen || undefined}
                    aria-label={label}
                    aria-multiline="true"
                    aria-required={required}
                    aria-invalid={excess > 0}
                    aria-placeholder={offered ?? placeholder ?? label}
                    aria-describedby={excess > 0 ? error : suggestionId}
                    placeholder={
                        <span
                            ref={offered ? pressThrough : undefined}
                            className={cn(
                                "text-primary-400",
                                // A suggestion is shown whole over the box, which keeps its
                                // height: a longer one scrolls inside it.
                                offered
                                    ? cn(
                                          "absolute inset-0 scrollbar-thin overflow-y-auto overscroll-contain wrap-break-word whitespace-pre-wrap",
                                          chat ? "p-2" : "px-3 py-2"
                                      )
                                    : cn(
                                          "pointer-events-none",
                                          chat
                                              ? "block p-2 wrap-anywhere"
                                              : "absolute top-2 left-3"
                                      )
                            )}
                        >
                            {offered ?? placeholder}
                        </span>
                    }
                    className={cn(
                        "markdown-input overflow-auto",
                        chat
                            ? "w-full p-2 text-base leading-6 text-primary-50 outline-none"
                            : cn(
                                  fieldAppearance,
                                  "rounded-t-none border-0 bg-transparent shadow-none focus:outline-none"
                              ),
                        markdownContentStyles()
                    )}
                />
                {/* Controls of images inside a link are drawn here, outside the link. */}
                <div data-markdown-image-layer className="markdown-image-layer" />
            </div>
            <p id={hint} className="sr-only" aria-live="polite">
                {description}
            </p>
            <MarkdownCodeLanguage />
            {!disabled && editorPlugin}
            {excess > 0 && (
                <p id={error} role="alert" className="px-3 py-2 text-sm text-red-300">
                    Shorten by {excess} {excess === 1 ? "character" : "characters"}.
                </p>
            )}
        </div>
    );
}
