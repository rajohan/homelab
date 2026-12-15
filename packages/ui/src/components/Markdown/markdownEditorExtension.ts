import {
    $exportMimeTypeFromSelection,
    ClipboardImportExtension,
    GetClipboardDataExtension,
} from "@lexical/clipboard";
import { CodeIndentExtension, CodeNode } from "@lexical/code-core";
import { CodePrismExtension } from "@lexical/code-prism";
import { HistoryExtension } from "@lexical/history";
import {
    $isLinkNode,
    AutoLinkExtension,
    AutoLinkNode,
    TOGGLE_LINK_COMMAND,
} from "@lexical/link";
import { CheckListExtension, ListExtension } from "@lexical/list";
import {
    $convertSelectionToMarkdownString,
    $generateNodesFromMarkdownString,
    MdastAutolinkLiteralExtension,
    MdastCommonMarkExtension,
    MdastExtension,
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
    type BaseSelection,
    COMMAND_PRIORITY_HIGH,
    configExtension,
    defineExtension,
    HISTORY_PUSH_TAG,
    IS_CODE,
    mergeRegister,
    PASTE_COMMAND,
    PASTE_TAG,
    RootNode,
    TextNode,
} from "lexical";

import { copiedMarkdown, copyMarker } from "./markdownClipboard";
import { markdownCodeSurface } from "./markdownCodeSurface";
import { codeHighlightClasses, markdownTokenizer } from "./markdownCodeTokens";
import { markdownInlineExtension } from "./markdownInlineExtension";
import { markdownLanguage } from "./markdownLanguages";
import { matchWebAddress, webAddress } from "./markdownLinks";
import { markdownReferences } from "./markdownReferences";
import { registerTypedUnderline } from "./markdownTypedUnderline";

const endOnEnter = { enter: true };

// Lexical joins adjacent runs. Skip a code prefix and let the following
// plain run match its own address. Edits inside links use the full label.
function $matchTypedAddress(text: string) {
    const selection = $getSelection();
    const anchor = $isRangeSelection(selection) ? selection.anchor.getNode() : null;
    const parent = anchor?.getParent();
    if (
        $isTextNode(anchor) &&
        parent &&
        !$isLinkNode(parent) &&
        !anchor.getTextContent().endsWith(text)
    ) {
        for (const child of parent.getChildren()) {
            if (
                $isTextNode(child) &&
                child.hasFormat("code") &&
                text.includes(child.getTextContent())
            )
                return null;
        }
    }
    return matchWebAddress(text);
}

function $inCode(selection: BaseSelection) {
    return (
        $isRangeSelection(selection) &&
        selection.anchor.getNode().getTopLevelElement()?.getType() === "code"
    );
}
// Every paste and drop of Markdown goes through here. The tag makes it one step to undo
// and keeps what completes typed syntax from reading the inserted text as typing.
function $pasteMarkdown(selection: BaseSelection, source: string) {
    $addUpdateTag(PASTE_TAG);
    selection.insertNodes($generateNodesFromMarkdownString(source));
}

export const markdownEditorExtension = defineExtension({
    name: "homelab/MarkdownField",
    dependencies: [
        // A copy keeps what its plain text cannot: an image with its address, size and
        // link, and the formatting of the text. The Markdown of the selection is remembered
        // on this page, and the HTML of the copy names it in an element that shows nothing,
        // because HTML and plain text are the only flavours a page can read back for the
        // "Paste" entry of the editor's menu.
        configExtension(GetClipboardDataExtension, {
            $exportMimeType: {
                "text/html": [
                    (selection, next) => {
                        const html = next();
                        const source = $convertSelectionToMarkdownString(selection);
                        if (html === null || !source) return html;
                        const text = $exportMimeTypeFromSelection(
                            "text/plain",
                            selection
                        );
                        return html + copyMarker(source, text ?? "");
                    },
                ],
            },
        }),
        // Any page can put editor nodes on the clipboard, with styles and other state that
        // Markdown cannot hold, so nodes are never taken from it. What was copied from a
        // Markdown field on this page is pasted or dropped from its remembered Markdown.
        configExtension(ClipboardImportExtension, {
            $importMimeType: {
                "application/x-lexical-editor": [() => false],
                "text/html": [
                    (html, selection, next, clipboard) => {
                        const source = copiedMarkdown(
                            html,
                            clipboard.getData("text/plain")
                        );
                        if (source === null) return next();
                        if ($inCode(selection)) return false;
                        $pasteMarkdown(selection, source);
                        return true;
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
        configExtension(AutoLinkExtension, {
            matchers: [$matchTypedAddress],
            excludeParents: [
                (parent) => {
                    if (
                        parent instanceof CodeNode ||
                        $hasUpdateTag("markdown-load") ||
                        $hasUpdateTag(PASTE_TAG)
                    )
                        return true;
                    // Keep code and Markdown definitions literal.
                    const selection = $getSelection();
                    if (!$isRangeSelection(selection)) return true;
                    const anchor = selection.anchor.getNode();
                    return (
                        !$isTextNode(anchor) ||
                        anchor.hasFormat("code") ||
                        !anchor.getParent()?.is(parent) ||
                        !anchor.getTextContentSize() ||
                        anchor.getTextContent().includes("`") ||
                        /^\s*\[.+\]:/.test(parent.getTextContent())
                    );
                },
            ],
        }),
        configExtension(MdastExtension, {
            // Lexical normally exports automatically detected URLs as escaped text.
            // Serialize them as links before the operator can press Send or Save.
            exportRules: [
                {
                    type: AutoLinkNode,
                    $export: (node: AutoLinkNode, ctx) =>
                        node.getIsUnlinked()
                            ? ctx.next()
                            : {
                                  type: "link",
                                  url: node.getURL(),
                                  children: ctx.exportInline(node),
                              },
                },
            ],
        }),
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
        link: "text-accent-300 hover:text-link-hover",
        tableScrollableWrapper: "overflow-x-auto",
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
                // The browser can insert a fresh run before the empty caret after
                // inline code. Retire that placeholder once the run takes over.
                const after = node.getNextSibling();
                if (
                    node.getTextContentSize() &&
                    !node.hasFormat("code") &&
                    $isTextNode(after) &&
                    after.isUnmergeable() &&
                    after.isSimpleText() &&
                    !after.getTextContentSize() &&
                    !after.isSelected()
                )
                    after.remove();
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
                (event) => {
                    if (!event || !("clipboardData" in event)) return false;
                    const clipboard = event.clipboardData;
                    const selection = $getSelection();
                    if (
                        !clipboard ||
                        clipboard.files.length > 0 ||
                        !$isRangeSelection(selection)
                    )
                        return false;
                    // A copy made from one of these fields on this page is pasted from its
                    // Markdown by the import above; anything else is read as Markdown.
                    const source = clipboard.getData("text/plain");
                    if (copiedMarkdown(clipboard.getData("text/html"), source) !== null)
                        return false;
                    if (!source || $inCode(selection)) return false;
                    // Keep the selected label and its inline formatting when pasting a URL.
                    if (
                        !selection.isCollapsed() &&
                        webAddress(source) &&
                        selection
                            .getNodes()
                            .every(
                                (node) =>
                                    $isTextNode(node) &&
                                    node.isSimpleText() &&
                                    !node.hasFormat("code") &&
                                    !$isLinkNode(node.getParent())
                            ) &&
                        editor.dispatchCommand(TOGGLE_LINK_COMMAND, source)
                    ) {
                        event.preventDefault();
                        return true;
                    }
                    event.preventDefault();
                    $pasteMarkdown(selection, source);
                    return true;
                },
                COMMAND_PRIORITY_HIGH
            )
        );
    },
});
