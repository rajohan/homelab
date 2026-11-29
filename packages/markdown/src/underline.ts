import type { Parent, PhrasingContent, Root } from "mdast";
import { visit } from "unist-util-visit";

export interface Underline extends Parent {
    type: "underline";
    children: PhrasingContent[];
}
declare module "mdast" {
    interface RootContentMap {
        underline: Underline;
    }
    interface PhrasingContentMap {
        underline: Underline;
    }
}

// Underline has no CommonMark delimiter. Keep a standard inline HTML spelling on disk.
export const underlineSyntax = {
    transforms: [
        (tree: Root) => {
            visit(tree, (node) => {
                if (!("children" in node)) return;
                const children = node.children;
                const starts: number[] = [];
                for (let i = 0; i < children.length; i++) {
                    const child = children[i];
                    if (child?.type !== "html") continue;
                    if (/^<u>$/i.test(child.value)) {
                        starts.push(i);
                        continue;
                    }
                    if (!/^<\/u>$/i.test(child.value)) continue;
                    const start = starts.pop();
                    if (start === undefined) continue;
                    const open = children[start]?.position;
                    const end = child.position;
                    const span = children.slice(start + 1, i) as PhrasingContent[];
                    children.splice(start, i - start + 1, {
                        type: "underline",
                        ...(open && end
                            ? { position: { start: open.start, end: end.end } }
                            : {}),
                        children: span,
                        data: { hName: "u" },
                    });
                    i = start;
                }
            });
        },
    ],
};
