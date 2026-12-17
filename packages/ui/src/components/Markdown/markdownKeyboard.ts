import { parseMarkdown } from "@homelab/markdown/syntax";
import { $isCodeNode } from "@lexical/code-core";
import { $createLinkNode, $isLinkNode } from "@lexical/link";
import { $isListItemNode } from "@lexical/list";
import { $generateNodesFromMarkdownString } from "@lexical/mdast";
import { $createQuoteNode, $isHeadingNode, $isQuoteNode } from "@lexical/rich-text";
import {
    $addUpdateTag,
    $createParagraphNode,
    $getRoot,
    $getSelection,
    $getState,
    $hasUpdateTag,
    $isElementNode,
    $isLineBreakNode,
    $isParagraphNode,
    $isRangeSelection,
    $isTextNode,
    $setState,
    COMMAND_PRIORITY_HIGH,
    createState,
    DELETE_CHARACTER_COMMAND,
    HISTORIC_TAG,
    INDENT_CONTENT_COMMAND,
    INSERT_PARAGRAPH_COMMAND,
    KEY_BACKSPACE_COMMAND,
    KEY_ENTER_COMMAND,
    KEY_TAB_COMMAND,
    type LexicalEditor,
    mergeRegister,
    OUTDENT_CONTENT_COMMAND,
    type ParagraphNode,
    PASTE_TAG,
    SKIP_DOM_SELECTION_TAG,
    SKIP_SCROLL_INTO_VIEW_TAG,
    TextNode,
} from "lexical";

import { MarkdownDefinitionNode } from "./MarkdownDefinitionNode";

const openingFence = createState("markdownOpeningFence", {
    parse: (value) => (typeof value === "string" ? value : ""),
});

// Let the Markdown parser decide which punctuation belongs to the URL.
function $finishLink(node: TextNode, end: number) {
    if (!node.isSimpleText() || node.hasFormat("code") || $isLinkNode(node.getParent()))
        return;
    const text = node.getTextContent().slice(0, end);
    const match = /(?:^|\s)(https?:\/\/[^\s\\]+)$/i.exec(text);
    if (!match || text.includes("`") || /^\s*\[.+\]:/.test(text)) return;
    const word = match[1]!;
    const block = parseMarkdown(word).children[0];
    const link = block?.type === "paragraph" ? block.children[0] : null;
    if (link?.type !== "link" || !word.startsWith(link.url) || !URL.canParse(link.url))
        return;
    const url = new URL(link.url);
    if (url.username || url.password) return;
    const start = end - word.length;
    const label = node.splitText(start, start + link.url.length)[start ? 1 : 0]!;
    const wrapper = $createLinkNode(link.url);
    label.insertBefore(wrapper);
    wrapper.append(label);
}

function $openFence(paragraph: ParagraphNode, line: string) {
    const fence = line.match(/^ {0,3}(`{3,}|~{3,})([^\s`~]*)$/);
    if (!fence) return false;
    const [code] = $generateNodesFromMarkdownString(line);
    if (!$isCodeNode(code)) return false;
    $setState(code, openingFence, fence[1]!);
    paragraph.replace(code);
    code.selectStart();
    return true;
}

// Lift just the empty line, leaving quoted blocks on both sides in their original order.
function $exitEmptyQuoteLine() {
    const selection = $getSelection();
    if (!$isRangeSelection(selection) || !selection.isCollapsed()) return false;
    const point = selection.anchor;
    const anchor = point.getNode();
    const block = $isElementNode(anchor) ? anchor : anchor.getParent();
    const quote = $isQuoteNode(block) ? block : block?.getParent();
    if ((!$isParagraphNode(block) && !$isQuoteNode(block)) || !$isQuoteNode(quote))
        return false;
    const nodes = block.getChildren();
    const boundary =
        anchor === block
            ? point.offset
            : anchor.getIndexWithinParent() + Number(point.offset > 0);
    const previous = nodes[boundary - 1],
        next = nodes[boundary];
    if ((previous && !$isLineBreakNode(previous)) || (next && !$isLineBreakNode(next)))
        return false;
    if (block === quote && quote.isShadowRoot() && nodes.length > 0) return false;
    const following = block === quote ? [] : block.getNextSiblings();
    const remainingLine = nodes.slice(boundary + Number(Boolean(next)));
    if (remainingLine.length > 0)
        following.unshift($createParagraphNode().append(...remainingLine));
    if (following.length > 0)
        quote.insertAfter($createQuoteNode({ shadowRoot: true }).append(...following));
    previous?.remove();
    next?.remove();
    if (block !== quote && block.isEmpty()) block.remove();
    const outside = $createParagraphNode();
    quote.insertAfter(outside);
    if (quote.isEmpty()) quote.remove();
    outside.selectStart();
    return true;
}

function $backspaceAtEmptyBlock() {
    if ($exitEmptyQuoteLine()) return true;
    const selection = $getSelection();
    if (!$isRangeSelection(selection) || !selection.isCollapsed()) return false;
    const root = $getRoot();
    const block = root.getFirstChild();
    if (
        !($isHeadingNode(block) || $isParagraphNode(block)) ||
        !block.isEmpty() ||
        block.getIndent()
    )
        return false;
    const anchor = selection.anchor.getNode();
    if (!anchor.is(block) && !(anchor.is(root) && root.getChildrenSize() === 1))
        return false;
    if ($isHeadingNode(block)) {
        // There is no preceding character to measure with the browser selection.
        block.replace($createParagraphNode()).selectStart();
        $addUpdateTag(SKIP_SCROLL_INTO_VIEW_TAG);
    } else {
        if (root.getChildrenSize() !== 1) return false;
        if (selection.format || block.getTextFormat()) {
            selection.setFormat(0);
            block.setTextFormat(0);
        }
        if (selection.style || block.getTextStyle()) {
            selection.setStyle("");
            block.setTextStyle("");
        }
        // The caret is already in place. Reapplying it can pan the iOS viewport.
        $addUpdateTag(SKIP_DOM_SELECTION_TAG);
    }
    return true;
}

/** Let Markdown structures consume their editing keys before ordinary chat submission.
 * @param editor - Current field.
 * @param chat - Whether desktop Enter sends a message.
 * @param submit - Submit the containing form when it is ready.
 * @returns Listener cleanup.
 */
export function registerMarkdownKeys(
    editor: LexicalEditor,
    chat: boolean,
    submit: () => boolean
) {
    return mergeRegister(
        editor.registerNodeTransform(TextNode, (last) => {
            const block = last.getParent();
            if (!$isParagraphNode(block) || block.getLastChild() !== last) return;
            if (editor.isComposing() || last.hasFormat("code")) return;
            if (!/[ \u00A0]$/.test(last.getTextContent())) return;
            const selection = $getSelection();
            if (
                !$isRangeSelection(selection) ||
                !selection.isCollapsed() ||
                selection.anchor.key !== last.getKey() ||
                selection.anchor.offset !== last.getTextContentSize()
            )
                return;
            if ($openFence(block, block.getTextContent().slice(0, -1))) return;
            if (
                !$hasUpdateTag(HISTORIC_TAG) &&
                !$hasUpdateTag(PASTE_TAG) &&
                !$hasUpdateTag("markdown-load")
            )
                $finishLink(last, selection.anchor.offset - 1);
        }),
        editor.registerCommand(
            INSERT_PARAGRAPH_COMMAND,
            () => {
                const selection = $getSelection();
                if (!$isRangeSelection(selection)) return false;
                const anchor = selection.anchor.getNode();
                const block = $isElementNode(anchor) ? anchor : anchor.getParent();
                if ($exitEmptyQuoteLine()) return true;
                const region = $isQuoteNode(block) ? block : block?.getParent();
                if (!$isQuoteNode(region) && !(region instanceof MarkdownDefinitionNode))
                    return false;
                if (
                    $isParagraphNode(block) &&
                    block.isEmpty() &&
                    !block.getNextSibling()
                ) {
                    region.insertAfter($createParagraphNode()).selectStart();
                    block.remove();
                    if (region.isEmpty()) region.remove();
                } else {
                    if ($isQuoteNode(block) && !block.isShadowRoot()) {
                        const contents = block.getChildren();
                        block
                            .setIsShadowRoot(true)
                            .append($createParagraphNode().append(...contents));
                    }
                    selection.insertParagraph();
                }
                return true;
            },
            COMMAND_PRIORITY_HIGH
        ),
        editor.registerCommand(
            DELETE_CHARACTER_COMMAND,
            (backward) => backward && !editor.isComposing() && $backspaceAtEmptyBlock(),
            COMMAND_PRIORITY_HIGH
        ),
        editor.registerCommand(
            KEY_BACKSPACE_COMMAND,
            (event) => {
                if (
                    !event.cancelable ||
                    event.isComposing ||
                    editor.isComposing() ||
                    !$backspaceAtEmptyBlock()
                )
                    return false;
                event.preventDefault();
                return true;
            },
            COMMAND_PRIORITY_HIGH
        ),
        editor.registerCommand(
            KEY_TAB_COMMAND,
            (event) => {
                const selection = $getSelection();
                if (!$isRangeSelection(selection)) return false;
                const node = selection.anchor.getNode();
                const item = [node, ...node.getParents()].find(
                    (n) =>
                        $isListItemNode(n) ||
                        $isCodeNode(n) ||
                        n.getType() === "tablecell"
                );
                if (!$isListItemNode(item) || (event.shiftKey && item.getIndent() === 0))
                    return false;
                const handled = editor.dispatchCommand(
                    event.shiftKey ? OUTDENT_CONTENT_COMMAND : INDENT_CONTENT_COMMAND,
                    undefined
                );
                if (handled) event.preventDefault();
                return handled;
            },
            COMMAND_PRIORITY_HIGH
        ),
        editor.registerCommand(
            KEY_ENTER_COMMAND,
            (event) => {
                if (!event || event.isComposing || editor.isComposing() || event.altKey)
                    return false;
                const selection = $getSelection();
                if (!$isRangeSelection(selection)) return false;
                const anchor = selection.anchor.getNode();
                const block = $isElementNode(anchor) ? anchor : anchor.getParent();
                const top = anchor.getTopLevelElement();
                if ($isCodeNode(top)) {
                    const fence = $getState(top, openingFence);
                    if (
                        !fence ||
                        !selection.isCollapsed() ||
                        anchor !== top.getLastChild() ||
                        selection.anchor.offset !== anchor.getTextContentSize() ||
                        !anchor.getTextContent().trimEnd().endsWith(fence[0]!)
                    )
                        return false;
                    const previous = anchor.getPreviousSiblings();
                    const boundary = previous.findLastIndex((node) =>
                        $isLineBreakNode(node)
                    );
                    const lastLine = [...previous.slice(boundary + 1), anchor];
                    const closing = lastLine
                        .map((node) => node.getTextContent())
                        .join("")
                        .trimEnd();
                    if (
                        /^ {0,3}(?:`{3,}|~{3,})$/.test(closing) &&
                        closing.trimStart().startsWith(fence)
                    ) {
                        event.preventDefault();
                        for (const node of lastLine) node.remove();
                        previous[boundary]?.remove();
                        top.insertAfter($createParagraphNode()).selectStart();
                        return true;
                    }
                    return false;
                }
                if (
                    $isParagraphNode(block) &&
                    selection.isCollapsed() &&
                    selection.anchor.offset === anchor.getTextContentSize()
                ) {
                    if ($isTextNode(anchor)) $finishLink(anchor, selection.anchor.offset);
                    const line = block.getTextContent();
                    if ($openFence(block, line)) {
                        event.preventDefault();
                        return true;
                    }
                    if (/^ {0,3}(?:[-*_][ \t]*){3,}$/.test(line)) {
                        const [rule] = $generateNodesFromMarkdownString(line);
                        if (rule?.getType() === "horizontalrule") {
                            event.preventDefault();
                            block.replace(rule);
                            rule.insertAfter($createParagraphNode()).selectStart();
                            return true;
                        }
                    }
                }
                if (
                    $isQuoteNode(block) ||
                    ($isParagraphNode(block) &&
                        ($isQuoteNode(block.getParent()) ||
                            block.getParent() instanceof MarkdownDefinitionNode))
                ) {
                    event.preventDefault();
                    if (event.shiftKey) selection.insertLineBreak(false);
                    else editor.dispatchCommand(INSERT_PARAGRAPH_COMMAND, undefined);
                    return true;
                }
                if (!chat) return false;
                if (event.shiftKey) {
                    event.preventDefault();
                    return editor.dispatchCommand(INSERT_PARAGRAPH_COMMAND, undefined);
                }
                if (
                    !$isParagraphNode(top) ||
                    top.getParent() !== $getRoot() ||
                    !globalThis.matchMedia("(pointer: fine)").matches
                )
                    return false;
                if (!submit()) return false;
                event.preventDefault();
                return true;
            },
            COMMAND_PRIORITY_HIGH
        )
    );
}
