import { parseMarkdown } from "@homelab/markdown/syntax";
import type { Heading, Root, RootContent } from "mdast";
import { CONTINUE, SKIP, visit } from "unist-util-visit";

type Section = {
    value: string;
    label: string;
    part: number;
    position: number;
    line: number;
};

function headingText(heading: Heading) {
    let text = "";
    visit(heading, (node) => {
        if (node.type === "text" || node.type === "inlineCode") text += node.value;
        if (node.type === "image" || node.type === "imageReference")
            text += node.alt ?? "";
    });
    return text.trim();
}

/** Parse the entire document before paginating it. Only complete top-level blocks
 * can start a page, and every page resolves references in the original order.
 * @param markdown - Stored Markdown including any title.
 * @param title - Page title already displayed in the Inspector.
 * @returns Page trees, heading choices and their original one-based source lines.
 */
export function outline(markdown: string, title: string) {
    const tree = parseMarkdown(markdown);
    if (markdown.startsWith("# " + title + "\n")) tree.children.shift();
    const definitions: RootContent[] = [];
    visit(tree, (node) => {
        if (node.type === "definition" || node.type === "footnoteDefinition") {
            definitions.push(node);
            return SKIP;
        }
        return CONTINUE;
    });

    const starts = [1];
    const sections: Section[] = [];
    const used = new Map<string, number>();
    const parts: Root[] = [{ type: "root", children: [] }];
    let start = 0;
    let position = 0;
    for (const block of tree.children) {
        if (block.type === "definition" || block.type === "footnoteDefinition") continue;
        const offset = block.position?.start.offset ?? start;
        if (
            markdown.length >= 36_000 &&
            parts.at(-1)!.children.length > 0 &&
            offset - start >= (block.type === "heading" ? 14_000 : 23_500)
        ) {
            start = offset;
            position = 0;
            starts.push(block.position!.start.line);
            parts.push({ type: "root", children: [] });
        }
        parts.at(-1)!.children.push(block);
        visit(block, (node) => {
            if (node.type === "footnoteDefinition") return SKIP;
            if (node.type !== "heading") return CONTINUE;
            const label = headingText(node);
            const base =
                label
                    .toLowerCase()
                    .replaceAll(/[^\p{L}\p{M}\p{N} _-]/gu, "")
                    .replaceAll(" ", "-")
                    .slice(0, 330) || "heading";
            let value = base;
            let suffix = used.get(base) ?? 1;
            while (used.has(value)) value = base + "-" + suffix++;
            used.set(base, suffix);
            used.set(value, 1);
            sections.push({
                value,
                label: label.slice(0, 140) || "Heading",
                line: node.position!.start.line,
                part: parts.length - 1,
                position: position++,
            });
            return SKIP;
        });
    }
    // Include definitions once per rendered fragment. The renderer only emits
    // footnotes referenced by that fragment, with its own reference backlinks.
    return { sections, starts, parts, definitions };
}
