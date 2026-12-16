import { parseMarkdown } from "@homelab/markdown/syntax";
import { visit } from "unist-util-visit";

/** Normalize editor-only inline marks before the server formats the message.
 * @param source - Markdown exported by the shared editor.
 * @returns Markdown with explicit tags only at parsed mark boundaries. Code,
 * escapes and literal delimiters elsewhere in the message stay untouched.
 */
export function emailMarkdown(source: string) {
    if (!/[~^]|==/.test(source)) return source;
    const changes: { offset: number; width: number; tag: string }[] = [];
    visit(parseMarkdown(source), (node) => {
        const kind = node.type;
        if (kind !== "sub" && kind !== "sup" && kind !== "mark") return;
        const start = node.position?.start.offset;
        const end = node.position?.end.offset;
        if (start === undefined || end === undefined) return;
        const width = kind === "mark" ? 2 : 1;
        changes.push(
            { offset: start, width, tag: "<" + kind + ">" },
            { offset: end - width, width, tag: "</" + kind + ">" }
        );
    });
    let output = "",
        cursor = 0;
    for (const { offset, width, tag } of changes.toSorted(
        (a, b) => a.offset - b.offset
    )) {
        output += source.slice(cursor, offset) + tag;
        cursor = offset + width;
    }
    return output + source.slice(cursor);
}
