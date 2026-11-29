import {
    markHighlight,
    markHighlightFromMarkdown,
    markHighlightToMarkdown,
} from "@ai-markdown/remark-mark-highlight";
import {
    gfmStrikethroughFromMarkdown,
    gfmStrikethroughToMarkdown,
} from "mdast-util-gfm-strikethrough";
import { type Sub, type Sup, supersubFromMarkdown } from "mdast-util-lemmy-supersub";
import type { Options } from "mdast-util-to-markdown";
import { gfmStrikethrough } from "micromark-extension-gfm-strikethrough";
import { supersub } from "micromark-extension-lemmy-supersub";
import remarkGemoji from "remark-gemoji";
import remarkGfm from "remark-gfm";
import remarkParse from "remark-parse";
import { type PluggableList, type Processor, unified } from "unified";

import { imageLayoutSyntax } from "./imageLayout";
import { type Underline, underlineSyntax } from "./underline";

export const inlineSyntax = [
    supersub,
    markHighlight(),
    gfmStrikethrough({ singleTilde: false }),
];
export const inlineTree = [
    imageLayoutSyntax,
    underlineSyntax,
    supersubFromMarkdown(),
    markHighlightFromMarkdown,
    gfmStrikethroughFromMarkdown(),
];
const scriptHandler: NonNullable<Options["handlers"]>["sup"] = (
    node: Sub | Sup,
    _,
    state,
    info
) => {
    const marker = node.type === "sup" ? "^" : "~";
    return (
        marker +
        state.containerPhrasing(node, { ...info, before: marker, after: marker }) +
        marker
    );
};
export const inlineOutput: Options[] = [
    markHighlightToMarkdown,
    gfmStrikethroughToMarkdown(),
    {
        handlers: {
            sup: scriptHandler,
            sub: scriptHandler,
            underline: (node: Underline, _, state, info) =>
                "<u>" +
                state.containerPhrasing(node, { ...info, before: ">", after: "<" }) +
                "</u>",
        },
        unsafe: [{ character: "^", inConstruct: "phrasing" }],
    },
];
function inlineMarkdown(this: Processor) {
    const data = this.data();
    (data.micromarkExtensions ??= []).push(...inlineSyntax);
    (data.fromMarkdownExtensions ??= []).push(...inlineTree);
}
export const markdownPlugins: PluggableList = [
    [remarkGfm, { singleTilde: false }],
    inlineMarkdown,
    remarkGemoji,
];

const documentParser = unified().use(remarkParse).use(markdownPlugins);
/** Read Markdown with the same grammar used for display and document references.
 * @param source - Markdown to parse.
 * @returns The parsed syntax tree.
 */
export function parseMarkdown(source: string) {
    return documentParser.parse(source);
}
