import { imageSize, withImageSize } from "@homelab/markdown/imageLayout";
import { inlineOutput, inlineSyntax, inlineTree } from "@homelab/markdown/syntax";
import { MdastExtension, type MdastImportContext, type MdastNode } from "@lexical/mdast";
import { nameToEmoji } from "gemoji";
import {
    $getSelection,
    $getState,
    $isRangeSelection,
    configExtension,
    defineExtension,
    IS_HIGHLIGHT,
    IS_STRIKETHROUGH,
    IS_SUBSCRIPT,
    IS_SUPERSCRIPT,
    IS_UNDERLINE,
    TextNode,
} from "lexical";
import type { Delete, Image, PhrasingContent } from "mdast";

import { $makeMarkdownImage, imageState, MarkdownImageNode } from "./MarkdownImageNode";

const formats = {
    underline: IS_UNDERLINE,
    mark: IS_HIGHLIGHT,
    sub: IS_SUBSCRIPT,
    sup: IS_SUPERSCRIPT,
} as const;
const kinds = ["mark", "sub", "sup", "underline"] as const;
const tags = {
    underline: "underline",
    mark: "highlight",
    sub: "subscript",
    sup: "superscript",
} as const;

export const markdownInlineExtension = defineExtension({
    name: "homelab/MarkdownInline",
    nodes: [MarkdownImageNode],
    dependencies: [
        configExtension(MdastExtension, {
            micromarkExtensions: inlineSyntax,
            mdastExtensions: inlineTree,
            toMarkdownExtensions: inlineOutput,
            inlineShortcutTypes: ["mark", "sub", "sup", "image", "delete"],
            inlineShortcutTriggers: ["=", "^", "~", ")"],
            importRules: [
                {
                    type: "delete",
                    $import: (node: Delete, ctx) =>
                        ctx.importChildren(node, IS_STRIKETHROUGH),
                },
                ...kinds.map((kind) => ({
                    type: kind,
                    $import: (
                        node: Extract<MdastNode, { type: typeof kind }>,
                        ctx: MdastImportContext
                    ) => ctx.importChildren(node, formats[kind]),
                })),
                {
                    type: "image",
                    $import: (node: Image) =>
                        $makeMarkdownImage(
                            node.url,
                            node.alt,
                            node.title,
                            imageSize(
                                node.data?.hProperties?.dataImageLayout,
                                node.data?.hProperties?.width
                            )
                        ),
                },
            ],
            exportRules: [
                {
                    type: MarkdownImageNode,
                    $export: (node: MarkdownImageNode) => {
                        const { url, alt, title } = $getState(node, imageState);
                        return withImageSize(
                            { type: "image", url, alt, title: title || null },
                            $getState(node, imageState)
                        );
                    },
                },
                {
                    type: TextNode,
                    $export: (node: TextNode, ctx) => {
                        let children = ctx.next() as PhrasingContent[];
                        for (const kind of kinds)
                            if (node.hasFormat(tags[kind]))
                                children = [{ type: kind, children }];
                        return children;
                    },
                },
            ],
        }),
    ],
    register(editor) {
        return editor.registerNodeTransform(TextNode, (node) => {
            if (node.hasFormat("code") || node.getTopLevelElement()?.getType() === "code")
                return;
            const original = node.getTextContent();
            if (!original.includes(":") || original.includes("`")) return;
            const selection = $getSelection();
            const matches = [...original.matchAll(/:(\+1|[-\w]+):/g)];
            for (const match of matches.toReversed()) {
                const key = match[1]!;
                if (!Object.hasOwn(nameToEmoji, key)) continue;
                const emoji = nameToEmoji[key]!;
                const start = match.index;
                const end = start + match[0].length;
                node.spliceText(start, match[0].length, emoji);
                if (!$isRangeSelection(selection)) continue;
                for (const point of [selection.anchor, selection.focus]) {
                    if (point.key !== node.getKey() || point.offset <= start) continue;
                    const position =
                        point.offset >= end
                            ? point.offset + emoji.length - match[0].length
                            : start + emoji.length;
                    point.set(node.getKey(), position, "text");
                }
            }
        });
    },
});
