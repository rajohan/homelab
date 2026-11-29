import type { Root, RootContent } from "hast";
import rehypeRaw from "rehype-raw";
import rehypeSanitize from "rehype-sanitize";
import remarkParse from "remark-parse";
import remarkRehype from "remark-rehype";
import { unified } from "unified";

import { markdownPlugins } from "./syntax";

const preview = unified()
    .use(remarkParse)
    .use(markdownPlugins)
    .use(remarkRehype, { allowDangerousHtml: true })
    .use(rehypeRaw)
    .use(rehypeSanitize);
const blocks = new Set([
    "p",
    "br",
    "li",
    "ul",
    "ol",
    "pre",
    "hr",
    "h1",
    "h2",
    "h3",
    "h4",
    "h5",
    "h6",
    "tr",
    "th",
    "td",
    "dt",
    "dd",
    "div",
    "blockquote",
]);

function collect(node: Root | RootContent): string {
    if (node.type === "text") return node.value;
    if (node.type !== "element" && node.type !== "root") return "";
    if (node.type === "root")
        return node.children.map((child) => collect(child)).join("");
    const { tagName, properties, children } = node;
    if (tagName === "img") return String(properties.alt ?? "");
    if (
        tagName === "input" ||
        properties.dataFootnoteBackref !== undefined ||
        properties.id === "user-content-footnote-label"
    )
        return "";
    const content = children.map((child) => collect(child)).join("");
    return blocks.has(tagName) ? " " + content + " " : content;
}

/** Make a noninteractive, single-line excerpt after applying the document's Markdown grammar.
 * @param markdown - Full source before truncation.
 * @returns Plain text with spacing at block boundaries and image descriptions.
 */
export function markdownPreview(markdown: string) {
    return collect(preview.runSync(preview.parse(markdown)))
        .replaceAll(/\s+/gu, " ")
        .trim();
}
