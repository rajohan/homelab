import { type MarkdownMention, markdownMentions } from "@homelab/markdown/mentions";
import { $getRoot, type LexicalEditor, type TextNode } from "lexical";

import { AGENT_MENTION } from "./chatAgents";

export interface EditorReference extends MarkdownMention {
    range: StaticRange;
}

/** Measure a highlighted text span in its current editor viewport.
 * @param span - Text and offsets captured after Lexical reconciled the document.
 * @returns A DOM range for hit testing and positioning, or null if the editor replaced the text.
 */
export function measureReference(span: StaticRange): Range | null {
    const text = span.startContainer;
    if (!(text instanceof Text) || !text.isConnected || span.endOffset > text.length)
        return null;
    const range = text.ownerDocument.createRange();
    range.setStart(text, span.startOffset);
    range.setEnd(text, span.endOffset);
    return range;
}

/** Check whether text belongs to ordinary editable prose.
 * @param node - Editor text node.
 * @returns Whether dashboard reference detection applies.
 */
export function isReferenceProse(node: TextNode) {
    return (
        !node.hasFormat("code") &&
        !node.isTextEntity() &&
        !node
            .getParents()
            .some((p) =>
                ["code", "link", "autolink", "markdown-definition"].includes(p.getType())
            )
    );
}

/** The DOM text Lexical committed for a prose node, outside links, code and citations.
 * @param editor - Current Markdown editor, inside a Lexical read.
 * @param node - Editor text node.
 * @returns The rendered text, or null when it is not ordinary prose or not yet rendered.
 */
function committedText(editor: LexicalEditor, node: TextNode): Node | null {
    if (!isReferenceProse(node)) return null;
    const el = editor.getElementByKey(node.getKey());
    if (!el || el.closest("a,pre,code,[data-markdown-citation]")) return null;
    const text = el.ownerDocument.createTreeWalker(el, NodeFilter.SHOW_TEXT).nextNode();
    return text?.textContent === node.getTextContent() ? text : null;
}

/** Anchor references to committed text nodes, including when the scroll viewport reparents them.
 * @param editor - Current Markdown editor, inside a Lexical read.
 * @returns References in committed editor text.
 */
export function editorReferences(editor: LexicalEditor): EditorReference[] {
    const result: EditorReference[] = [];
    for (const node of $getRoot().getAllTextNodes()) {
        if (!isReferenceProse(node)) continue;
        const matches = markdownMentions(node.getTextContent());
        if (matches.length === 0) continue;
        const text = committedText(editor, node);
        if (!text) continue;
        for (const mention of matches) {
            const range = new StaticRange({
                startContainer: text,
                startOffset: mention.start,
                endContainer: text,
                endOffset: mention.end,
            });
            result.push({ ...mention, range });
        }
    }
    return result;
}

/** Find the agents a chat message addresses, as the server reads them.
 * @param editor - Current Markdown editor, inside a Lexical read.
 * @param names - Lower-case names the message's Markdown addresses, with all and mira.
 * @returns The ranges of each @name in committed editor text.
 */
export function editorAgentMentions(
    editor: LexicalEditor,
    names: ReadonlySet<string>
): StaticRange[] {
    const result: StaticRange[] = [];
    for (const node of $getRoot().getAllTextNodes()) {
        const content = node.getTextContent();
        if (!content.includes("@")) continue;
        const text = committedText(editor, node);
        if (!text) continue;
        for (const match of content.matchAll(AGENT_MENTION)) {
            if (!names.has(match[1]!.toLowerCase())) continue;
            result.push(
                new StaticRange({
                    startContainer: text,
                    startOffset: match.index,
                    endContainer: text,
                    endOffset: match.index + match[0].length,
                })
            );
        }
    }
    return result;
}
