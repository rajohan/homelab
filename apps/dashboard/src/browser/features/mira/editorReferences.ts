import { type MarkdownMention, markdownMentions } from "@homelab/markdown/mentions";
import { $getRoot, type LexicalEditor, type TextNode } from "lexical";

export interface EditorReference extends MarkdownMention {
    range: Range;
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

/** Read live DOM ranges without modifying editor nodes, selection or undo history.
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
            const range = el.ownerDocument.createRange();
            range.setStart(text, mention.start);
            range.setEnd(text, mention.end);
            result.push({ ...mention, range });
        }
    }
    return result;
}
