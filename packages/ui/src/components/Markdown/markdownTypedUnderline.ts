import { parseMarkdown } from "@homelab/markdown/syntax";
import {
    $addUpdateTag,
    $getSelection,
    $isRangeSelection,
    $isTextNode,
    HISTORIC_TAG,
    HISTORY_PUSH_TAG,
    type LexicalEditor,
    PASTE_TAG,
    type TextNode,
} from "lexical";

function $finishUnderline() {
    const selection = $getSelection();
    if (
        !$isRangeSelection(selection) ||
        !selection.isCollapsed() ||
        selection.anchor.type !== "text"
    )
        return;
    const last = selection.anchor.getNode();
    if (!$isTextNode(last) || last.getParents().some((p) => p.getType() === "code"))
        return;
    const runs: TextNode[] = [];
    for (let node = last.getLatest(); node.isSimpleText() && !node.hasFormat("code");) {
        runs.unshift(node);
        const prev = node.getPreviousSibling();
        if (!$isTextNode(prev)) break;
        node = prev;
    }
    const prefix = runs
        .map((n) =>
            n === last
                ? n.getTextContent().slice(0, selection.anchor.offset)
                : n.getTextContent()
        )
        .join("");
    if (!prefix.toLowerCase().endsWith("</u>")) return;
    const block = parseMarkdown(prefix).children.at(-1);
    const tag = block?.type === "paragraph" ? block.children.at(-1) : null;
    if (
        tag?.type !== "underline" ||
        tag.position?.start.offset === undefined ||
        tag.position.end.offset !== prefix.length
    )
        return;
    const open = tag.position.start.offset,
        content = open + 3,
        close = prefix.length - 4,
        end = prefix.length;
    if (content >= close) return;
    const format = selection.format,
        style = selection.style;
    let position = 0,
        tail: TextNode | null = null;
    for (const node of runs) {
        const size = node.getTextContentSize();
        const cuts = [open, content, close, end]
            .map((x) => x - position)
            .filter((x) => x > 0 && x < size);
        for (const part of cuts.length > 0 ? node.splitText(...cuts) : [node]) {
            const start = position;
            position += part.getTextContentSize();
            if (start >= content && start < close) {
                if (!part.hasFormat("underline")) part.toggleFormat("underline");
                tail = part;
            } else if (
                (start >= open && start < content) ||
                (start >= close && start < end)
            )
                part.remove();
        }
    }
    if (tail) {
        const after = tail.selectEnd();
        after.setFormat(format);
        after.setStyle(style);
    }
    $addUpdateTag(HISTORY_PUSH_TAG);
}

/** Complete a typed underline across text runs and native multi-character input commits.
 * @param editor - Markdown field receiving the edit.
 * @returns The listener cleanup.
 */
export function registerTypedUnderline(editor: LexicalEditor) {
    return editor.registerUpdateListener(({ editorState, dirtyLeaves, tags }) => {
        if (
            dirtyLeaves.size === 0 ||
            editor.isComposing() ||
            tags.has(HISTORIC_TAG) ||
            tags.has(PASTE_TAG) ||
            tags.has("markdown-load")
        )
            return;
        const closed = editorState.read(() => {
            const s = $getSelection();
            if (
                !$isRangeSelection(s) ||
                !s.isCollapsed() ||
                !dirtyLeaves.has(s.anchor.key)
            )
                return false;
            const node = s.anchor.getNode();
            return (
                $isTextNode(node) &&
                node.getTextContent().slice(0, s.anchor.offset).endsWith(">")
            );
        });
        if (closed) editor.update($finishUnderline);
    });
}
