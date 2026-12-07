import { $convertFromMarkdownString, $convertToMarkdownString } from "@lexical/mdast";
import { useLexicalComposerContext } from "@lexical/react/LexicalComposerContext";
import { ContentEditable } from "@lexical/react/LexicalContentEditable";
import {
    $getNodeByKey,
    $getRoot,
    $getSelection,
    $isRangeSelection,
    $setSelection,
    CLEAR_HISTORY_COMMAND,
    type RangeSelection,
    SKIP_DOM_SELECTION_TAG,
} from "lexical";
import {
    type Ref,
    useContext,
    useEffectEvent,
    useImperativeHandle,
    useLayoutEffect,
    useRef,
} from "react";

import { useOverlayScrollbars } from "../../hooks/useOverlayScrollbars";
import { cn } from "../../lib/classNames";
import { usesNativeTouchScroll } from "../../lib/usesNativeTouchScroll";
import { fieldAppearance } from "../Input/inputStyles";
import { MarkdownCodeLanguage } from "./MarkdownCodeLanguage";
import { markdownContentStyles } from "./markdownContentStyles";
import { MarkdownEditorPluginContext } from "./MarkdownContexts";
import { registerFieldScroll } from "./markdownFieldScroll";
import { registerMarkdownKeys } from "./markdownKeyboard";
import { MarkdownToolbar } from "./MarkdownToolbar";
import { useEditorFrame } from "./useEditorFrame";

export interface MarkdownFieldHandle {
    readonly insertText: (text: string) => void;
}

export interface MarkdownFieldProps {
    readonly ref?: Ref<MarkdownFieldHandle>;
    readonly label: string;
    readonly value: string;
    readonly onChange: (value: string) => void;
    readonly placeholder?: string;
    readonly disabled?: boolean;
    readonly chat?: boolean;
    readonly canSubmitOnEnter?: boolean;
    readonly maxLength: number;
    readonly required?: boolean;
}

/** Bind a Markdown string to the current Lexical editor while preserving selection across React renders.
 * @returns A labelled editable region and its length feedback.
 */
export function MarkdownFieldInput({
    ref,
    label,
    value,
    onChange,
    placeholder,
    disabled = false,
    chat = false,
    canSubmitOnEnter = false,
    maxLength,
    required = false,
}: MarkdownFieldProps) {
    const editorPlugin = useContext(MarkdownEditorPluginContext);
    const [editor] = useLexicalComposerContext();
    const viewport = useRef<HTMLDivElement>(null);
    const surface = useRef<HTMLDivElement>(null);
    const nativeChat = chat && usesNativeTouchScroll();
    useEditorFrame(surface);
    useLayoutEffect(
        () => (nativeChat ? registerFieldScroll(editor) : undefined),
        [editor, nativeChat]
    );
    useOverlayScrollbars(viewport);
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
                    "rounded-lg border border-primary-700 bg-primary-950 focus-within:border-accent-400"
            )}
        >
            <MarkdownToolbar label={label} disabled={disabled} chat={chat} />
            <div className="markdown-field-frame relative min-w-0">
                <ContentEditable
                    ref={viewport}
                    aria-label={label}
                    aria-multiline="true"
                    aria-required={required}
                    aria-invalid={value.length > maxLength}
                    aria-placeholder={placeholder ?? label}
                    placeholder={
                        <span
                            className={cn(
                                "pointer-events-none absolute text-primary-400",
                                chat ? "top-2 left-2" : "top-2 left-3"
                            )}
                        >
                            {placeholder}
                        </span>
                    }
                    className={cn(
                        "markdown-input overflow-auto",
                        chat
                            ? "w-full p-2 text-base leading-6 text-primary-50 outline-none"
                            : cn(
                                  fieldAppearance,
                                  "rounded-t-none border-0 shadow-none focus:outline-none"
                              ),
                        markdownContentStyles()
                    )}
                />
                {/* Controls of images inside a link are drawn here, outside the link. */}
                <div data-markdown-image-layer className="markdown-image-layer" />
            </div>
            <MarkdownCodeLanguage />
            {!disabled && editorPlugin}
            {value.length > maxLength && (
                <p role="alert" className="px-2 text-sm text-red-300">
                    Shorten by {value.length - maxLength} characters.
                </p>
            )}
        </div>
    );
}
