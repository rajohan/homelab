import {
    $exportMimeTypeFromSelection,
    GetClipboardDataExtension,
} from "@lexical/clipboard";
import { CodeIndentExtension, CodeNode } from "@lexical/code-core";
import { CodePrismExtension } from "@lexical/code-prism";
import { HistoryExtension } from "@lexical/history";
import { LinkExtension } from "@lexical/link";
import { CheckListExtension, ListExtension } from "@lexical/list";
import {
    $generateNodesFromMarkdownString,
    MdastAutolinkLiteralExtension,
    MdastCommonMarkExtension,
    MdastShadowRootQuoteExtension,
    MdastShortcutsExtension,
    MdastTableExtension,
    MdastTaskListExtension,
} from "@lexical/mdast";
import { RichTextExtension } from "@lexical/rich-text";
import { TableExtension } from "@lexical/table";
import {
    $addUpdateTag,
    $createTextNode,
    $getRoot,
    $getSelection,
    $hasUpdateTag,
    $isParagraphNode,
    $isRangeSelection,
    $isTextNode,
    COMMAND_PRIORITY_HIGH,
    configExtension,
    defineExtension,
    HISTORY_PUSH_TAG,
    IS_CODE,
    type LexicalEditor,
    mergeRegister,
    PASTE_COMMAND,
    PASTE_TAG,
    RootNode,
    TextNode,
} from "lexical";

import { markdownCodeSurface } from "./markdownCodeSurface";
import { codeHighlightClasses, markdownTokenizer } from "./markdownCodeTokens";
import { markdownInlineExtension } from "./markdownInlineExtension";
import { markdownLanguage } from "./markdownLanguages";
import { markdownReferences } from "./markdownReferences";
import { registerTypedUnderline } from "./markdownTypedUnderline";

const endOnEnter = { enter: true };

// Whether a clipboard payload was copied from an editor with this configuration.
function ownNodes(payload: string, editor: LexicalEditor) {
    if (!payload) return false;
    try {
        const copied = JSON.parse(payload) as { namespace?: unknown; nodes?: unknown };
        return (
            copied.namespace === editor._config.namespace && Array.isArray(copied.nodes)
        );
    } catch {
        return false;
    }
}

export const markdownEditorExtension = defineExtension({
    name: "homelab/MarkdownField",
    // Shared by every field, so that what is copied in one can be pasted as nodes in another.
    namespace: "homelab/MarkdownField",
    dependencies: [
        // A page can read HTML and plain text from the clipboard, but not the flavour that
        // holds the copied nodes. The HTML of a copy carries them as well, in an element
        // that shows nothing, for the "Paste" entry of the editor's menu.
        configExtension(GetClipboardDataExtension, {
            $exportMimeType: {
                "text/html": [
                    (selection, next) => {
                        const html = next();
                        const nodes = $exportMimeTypeFromSelection(
                            "application/x-lexical-editor",
                            selection
                        );
                        if (html === null || !nodes) return html;
                        const carrier = document.createElement("span");
                        carrier.dataset.markdownFieldNodes = nodes;
                        return html + carrier.outerHTML;
                    },
                ],
            },
        }),
        configExtension(RichTextExtension, {
            escapeFormatTriggers: {
                bold: endOnEnter,
                italic: endOnEnter,
                underline: endOnEnter,
                highlight: endOnEnter,
                strikethrough: endOnEnter,
                code: endOnEnter,
            },
        }),
        HistoryExtension,
        ListExtension,
        LinkExtension,
        CheckListExtension,
        TableExtension,
        configExtension(CodePrismExtension, {
            tokenizer: markdownTokenizer,
        }),
        configExtension(CodeIndentExtension, { escapeWithArrows: true, tabSize: 4 }),
        MdastCommonMarkExtension,
        MdastAutolinkLiteralExtension,
        MdastTableExtension,
        MdastTaskListExtension,
        MdastShadowRootQuoteExtension,
        markdownCodeSurface,
        markdownInlineExtension,
        markdownReferences,
        MdastShortcutsExtension,
    ],
    theme: {
        text: {
            bold: "font-bold",
            italic: "italic",
            underline: "underline",
            underlineStrikethrough: "markdown-underlined-strike",
            strikethrough: "line-through",
            code: "markdown-inline-code",
        },
        list: {
            checklist: "markdown-checklist",
            nested: { listitem: "markdown-list-wrapper" },
        },
        code: "markdown-code-block",
        codeHighlight: codeHighlightClasses,
        link: "text-accent-300 underline",
    },
    register(editor) {
        return mergeRegister(
            registerTypedUnderline(editor),
            editor.registerNodeTransform(CodeNode, (node) => {
                const language = node.getLanguage();
                if (language && markdownLanguage(language) !== language)
                    node.setLanguage(markdownLanguage(language));
            }),
            editor.registerNodeTransform(TextNode, (node) => {
                if (!node.hasFormat("code") || !$hasUpdateTag(HISTORY_PUSH_TAG)) return;
                const s = $getSelection();
                if (
                    !$isRangeSelection(s) ||
                    !s.isCollapsed() ||
                    s.anchor.key !== node.getKey() ||
                    s.anchor.offset !== node.getTextContentSize()
                )
                    return;
                const closed = editor.getEditorState().read(() => {
                    const before = $getSelection();
                    if (!$isRangeSelection(before)) return false;
                    const original = before.anchor.getNode();
                    return (
                        $isTextNode(original) &&
                        !original.hasFormat("code") &&
                        original
                            .getTextContent()
                            .slice(0, before.anchor.offset)
                            .endsWith("`")
                    );
                });
                if (!closed) return;
                const format = node.getFormat() & ~IS_CODE;
                const next = node.getNextSibling();
                if ($isTextNode(next) && next.getFormat() === format) {
                    next.select(0, 0);
                    return;
                }
                // Give the browser a real caret position beyond the styled span without storing padding characters.
                const continuation = $createTextNode("")
                    .setFormat(format)
                    .toggleUnmergeable();
                node.insertAfter(continuation);
                continuation.select(0, 0);
            }),
            editor.registerNodeTransform(RootNode, (root) => {
                const p = root.getFirstChild();
                if (
                    !$isParagraphNode(p) ||
                    root.getChildrenSize() !== 1 ||
                    p.getChildrenSize() ||
                    !editor
                        .getEditorState()
                        .read(() => $getRoot().getTextContentSize() > 0)
                )
                    return;
                const selection = $getSelection();
                if ($isRangeSelection(selection) && selection.isCollapsed()) {
                    if (p.getTextFormat() !== 0) p.setTextFormat(0);
                    if (selection.format !== 0) selection.setFormat(0);
                }
            }),
            editor.registerCommand(
                PASTE_COMMAND,
                (event, editor) => {
                    if (!event || !("clipboardData" in event)) return false;
                    const clipboard = event.clipboardData;
                    const selection = $getSelection();
                    if (
                        !clipboard ||
                        clipboard.files.length > 0 ||
                        !$isRangeSelection(selection)
                    )
                        return false;
                    // A copy from one of these fields carries its nodes. Pasting those keeps
                    // what plain text cannot: an image with its address, size and link,
                    // and the formatting of the text. Anything else is read as Markdown.
                    if (
                        ownNodes(
                            clipboard.getData("application/x-lexical-editor"),
                            editor
                        )
                    )
                        return false;
                    const source = clipboard.getData("text/plain");
                    if (
                        !source ||
                        selection.anchor.getNode().getTopLevelElement()?.getType() ===
                            "code"
                    )
                        return false;
                    event.preventDefault();
                    $addUpdateTag(PASTE_TAG);
                    selection.insertNodes($generateNodesFromMarkdownString(source));
                    return true;
                },
                COMMAND_PRIORITY_HIGH
            )
        );
    },
});
