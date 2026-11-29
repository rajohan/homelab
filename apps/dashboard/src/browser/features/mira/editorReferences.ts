import { type MarkdownMention, markdownMentions } from "@homelab/markdown/mentions";
import { $getRoot, type LexicalEditor, type TextNode } from "lexical";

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
        const el = editor.getElementByKey(node.getKey());
        if (!el || el.closest("a,pre,code,[data-markdown-citation]")) continue;
        const text = el.ownerDocument
            .createTreeWalker(el, NodeFilter.SHOW_TEXT)
            .nextNode();
        if (!text || text.textContent !== node.getTextContent()) continue;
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
