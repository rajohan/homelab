import { imageSize, withImageSize } from "@homelab/markdown/imageLayout";
import { parseMarkdown } from "@homelab/markdown/syntax";
import { $getRenderContextValue, domOverride, DOMRenderExtension } from "@lexical/html";
import { $createLinkNode, LinkNode } from "@lexical/link";
import {
    $generateNodesFromMdast,
    MdastExtension,
    type MdastImportContext,
    RenderContextMarkdownSelection,
} from "@lexical/mdast";
import {
    $createParagraphNode,
    $createTextNode,
    $getNearestNodeFromDOMNode,
    $getRoot,
    $getSelection,
    $getState,
    $isParagraphNode,
    $isRangeSelection,
    $isTextNode,
    $nodesOfType,
    $setState,
    CLICK_COMMAND,
    COMMAND_PRIORITY_HIGH,
    configExtension,
    createState,
    defineExtension,
    mergeRegister,
    ParagraphNode,
    RootNode,
    TextNode,
} from "lexical";
import type {
    BlockContent,
    Definition,
    FootnoteDefinition,
    FootnoteReference,
    Html,
    ImageReference,
    LinkReference,
    PhrasingContent,
    Text as MarkdownTextNode,
} from "mdast";
import { gfmFootnoteFromMarkdown, gfmFootnoteToMarkdown } from "mdast-util-gfm-footnote";
import { gfmFootnote } from "micromark-extension-gfm-footnote";
import { visit } from "unist-util-visit";

import { MarkdownDefinitionNode } from "./MarkdownDefinitionNode";
import { $makeMarkdownImage, imageState, MarkdownImageNode } from "./MarkdownImageNode";

const literal = createState("markdownVerbatim", { parse: (value) => value === true });
const escapedText = createState("markdownEscapedText", {
    parse: (value) => value === true,
});
const citation = createState("markdownCitation", { parse: (value) => value === true });
const reference = createState("markdownReference", {
    parse: (value: unknown) => {
        if (
            !value ||
            typeof value !== "object" ||
            !("label" in value) ||
            typeof value.label !== "string"
        )
            return null;
        const referenceType =
            "referenceType" in value &&
            (value.referenceType === "shortcut" || value.referenceType === "collapsed")
                ? value.referenceType
                : "full";
        return { label: value.label, referenceType } as const;
    },
});
const notePrefix = /^\[\^([^\]\n]+)\]:[ \t]*/;
const definitionStart = /^ {0,3}\[[^\]\n]+\]:/;
function $literal(value: string) {
    return $setState($createTextNode(value), literal, true);
}
function $citation(label: string) {
    return $setState(
        $createTextNode(label).setFormat("superscript").setMode("token"),
        citation,
        true
    );
}
function $link(
    node: LinkReference,
    def: Definition | { url: string; title?: string | null },
    ctx: MdastImportContext
) {
    const link = $createLinkNode(def.url, { title: def.title ?? null }).append(
        ...ctx.importChildren(node)
    );
    return $setState(link, reference, {
        label: node.label ?? node.identifier,
        referenceType: node.referenceType,
    });
}
function spelling(
    node: {
        position?:
            | {
                  start: { offset?: number | undefined };
                  end: { offset?: number | undefined };
              }
            | undefined;
    },
    source: string
) {
    const start = node.position?.start.offset;
    const end = node.position?.end.offset;
    return start !== undefined && end !== undefined ? source.slice(start, end) : "";
}
function $note(node: FootnoteDefinition, ctx: MdastImportContext) {
    const block = new MarkdownDefinitionNode();
    block.append(...ctx.importChildren(node));
    let first = block.getFirstChild();
    if (!$isParagraphNode(first)) {
        const paragraph = $createParagraphNode();
        if (first) first.insertBefore(paragraph);
        else block.append(paragraph);
        first = paragraph;
    }
    if ($isParagraphNode(first))
        first.splice(0, 0, [
            $createTextNode("[^" + (node.label ?? node.identifier) + "]: "),
        ]);
    return block;
}
function $definitions() {
    const values = new Map<string, Definition>();
    for (const p of $nodesOfType(ParagraphNode)) {
        const first = p.getFirstChild();
        if (
            !first ||
            !definitionStart.test(first.getTextContent()) ||
            first.getTextContent().trimStart().startsWith("[^")
        )
            continue;
        const d = parseMarkdown(p.getTextContent()).children[0];
        if (d?.type === "definition" && !values.has(d.identifier))
            values.set(d.identifier, d);
    }
    return values;
}
// Keep an unresolved forward reference usable until its definition is written.
function preserveMarkers(children: PhrasingContent[]): PhrasingContent[] {
    return children.flatMap((n): PhrasingContent[] => {
        if (
            n.type === "emphasis" ||
            n.type === "strong" ||
            n.type === "delete" ||
            n.type === "mark" ||
            n.type === "sub" ||
            n.type === "sup"
        ) {
            return [{ ...n, children: preserveMarkers(n.children as PhrasingContent[]) }];
        }
        if (n.type !== "text" || (!n.value.includes("[") && !n.value.includes("<")))
            return [n];
        const spans = [
            ...n.value.matchAll(/(?<!\\)(?:\[\^[^\]\n]+\]|!?\[[^\]\n]+\]\[[^\]\n]*\])/g),
        ].map((m) => ({ start: m.index, end: m.index + m[0].length }));
        if (n.value.includes("<")) {
            visit(parseMarkdown(n.value), "html", (tag) => {
                const start = tag.position?.start.offset,
                    end = tag.position?.end.offset;
                if (start !== undefined && end !== undefined) spans.push({ start, end });
            });
        }
        const chunks: PhrasingContent[] = [];
        let start = 0;
        for (const span of spans.toSorted((a, b) => a.start - b.start || b.end - a.end)) {
            if (span.start < start) continue;
            if (span.start > start)
                chunks.push({ type: "text", value: n.value.slice(start, span.start) });
            chunks.push({ type: "html", value: n.value.slice(span.start, span.end) });
            start = span.end;
        }
        if (chunks.length === 0) return [n];
        if (start < n.value.length)
            chunks.push({ type: "text", value: n.value.slice(start) });
        return chunks;
    });
}
function $refreshReferences() {
    const defs = $definitions();
    for (const link of $nodesOfType(LinkNode)) {
        const ref = $getState(link, reference);
        if (!ref) continue;
        const def = defs.get(normalize(ref.label));
        const url = def?.url ?? "",
            title = def?.title ?? null;
        if (url !== link.getURL()) link.setURL(url);
        if (title !== link.getTitle()) link.setTitle(title);
    }
    for (const image of $nodesOfType(MarkdownImageNode)) {
        const r = $getState(image, reference);
        if (!r) continue;
        const def = defs.get(normalize(r.label));
        const current = $getState(image, imageState);
        const url = def?.url ?? "",
            title = def?.title ?? "";
        if (current.url !== url || current.title !== title)
            $setState(image, imageState, { ...current, url, title });
    }
    const notes = $nodesOfType(MarkdownDefinitionNode);
    const labels = notes.flatMap((n) => {
        const m = notePrefix.exec(n.getTextContent());
        return m ? [m[1]!] : [];
    });
    if (defs.size === 0 && labels.length === 0) return;
    const suffix =
        "\n\n" +
        [
            ...[...defs.values()].map((d) => "[" + d.identifier + "]: <" + d.url + ">"),
            ...labels.map((id) => "[^" + id + "]: note"),
        ].join("\n");
    for (const text of $getRoot().getAllTextNodes()) {
        const value = text.getTextContent(),
            p = text.getParent();
        if (
            !value.includes("[") ||
            text.getType() !== "text" ||
            text.hasFormat("code") ||
            $getState(text, literal) ||
            $getState(text, escapedText) ||
            $getState(text, citation) ||
            !p ||
            p instanceof LinkNode ||
            p.getType() === "code" ||
            definitionStart.test(p.getTextContent())
        )
            continue;
        const parsed = parseMarkdown(value + suffix).children[0];
        if (parsed?.type !== "paragraph") continue;
        // Work right to left so all offsets still refer to the original text node.
        for (const n of parsed.children.toReversed()) {
            if (
                n.type !== "linkReference" &&
                n.type !== "imageReference" &&
                n.type !== "footnoteReference"
            )
                continue;
            const start = n.position?.start.offset,
                end = n.position?.end.offset;
            if (
                start === undefined ||
                end === undefined ||
                end > text.getTextContentSize()
            )
                continue;
            const sel = $getSelection();
            if (
                !start &&
                end === value.length &&
                $isRangeSelection(sel) &&
                sel.anchor.key === text.getKey() &&
                sel.anchor.offset === end
            )
                continue;
            const label = n.label ?? n.identifier;
            const def = defs.get(n.identifier);
            let replacement;
            if (n.type === "footnoteReference") replacement = $citation(label);
            else if (def) {
                const [paragraph] = $generateNodesFromMdast({
                    type: "root",
                    children: [{ type: "paragraph", children: [n] }, def],
                });
                if ($isParagraphNode(paragraph)) replacement = paragraph.getFirstChild();
            }
            if (!replacement) continue;
            const parts = text.splitText(start, end);
            const part = parts[start === 0 ? 0 : 1];
            part?.replace(replacement);
        }
    }
}
// A copy can leave the definition behind, and where it is pasted the same label may be
// defined differently, so a copied reference is written with its destination instead.
// A reference without a definition has no destination to write and is copied as it is; a
// definition may give an empty destination, which is one.
function $inline(label: string) {
    return (
        $getRenderContextValue(RenderContextMarkdownSelection) !== null &&
        $definitions().has(normalize(label))
    );
}
function normalize(label: string) {
    return label.trim().replaceAll(/\s+/g, " ").toUpperCase().toLowerCase();
}
export const markdownReferences = defineExtension({
    name: "homelab/MarkdownReferences",
    nodes: [MarkdownDefinitionNode],
    dependencies: [
        configExtension(DOMRenderExtension, {
            overrides: [
                domOverride(
                    [TextNode],
                    {
                        $decorateDOM(node, previous, dom) {
                            if ($getState(node, citation)) {
                                dom.dataset.markdownCitation = node.getTextContent();
                                dom.title = "Go to footnote " + node.getTextContent();
                            } else if (previous && $getState(previous, citation)) {
                                delete dom.dataset.markdownCitation;
                                dom.removeAttribute("title");
                            }
                        },
                    },
                    { disabledForSession: () => true }
                ),
            ],
        }),
        configExtension(MdastExtension, {
            micromarkExtensions: [gfmFootnote()],
            mdastExtensions: [gfmFootnoteFromMarkdown()],
            toMarkdownExtensions: [gfmFootnoteToMarkdown()],
            importRules: [
                {
                    type: "text",
                    $import: (n: MarkdownTextNode, ctx) => {
                        const nodes = ctx.next();
                        const original = spelling(n, ctx.source);
                        if (/\\[[<]|&(?:lt|#0*60|#0*91);/i.test(original))
                            for (const node of nodes)
                                if ($isTextNode(node)) $setState(node, escapedText, true);
                        return nodes;
                    },
                },
                {
                    type: "footnoteReference",
                    $import: (n: FootnoteReference) => $citation(n.label ?? n.identifier),
                },
                { type: "footnoteDefinition", $import: $note },
                {
                    type: "definition",
                    $import: (n: Definition, ctx) =>
                        $createParagraphNode().append(
                            $literal(
                                spelling(n, ctx.source) ||
                                    "[" + n.identifier + "]: " + n.url
                            )
                        ),
                },
                {
                    type: "linkReference",
                    $import: (n: LinkReference, ctx) => {
                        const d = ctx.getDefinition(n.identifier);
                        return d ? $link(n, d, ctx) : $literal(spelling(n, ctx.source));
                    },
                },
                {
                    type: "imageReference",
                    $import: (n: ImageReference, ctx) => {
                        const d = ctx.getDefinition(n.identifier);
                        return d
                            ? $setState(
                                  $makeMarkdownImage(
                                      d.url,
                                      n.alt,
                                      d.title,
                                      imageSize(
                                          n.data?.hProperties?.dataImageLayout,
                                          n.data?.hProperties?.width
                                      )
                                  ),
                                  reference,
                                  {
                                      label: n.label ?? n.identifier,
                                      referenceType: n.referenceType,
                                  }
                              )
                            : $literal(spelling(n, ctx.source));
                    },
                },
                { type: "html", $import: (n: Html) => $literal(n.value) },
            ],
            exportRules: [
                {
                    type: LinkNode,
                    $export: (n: LinkNode, ctx) => {
                        const r = $getState(n, reference);
                        return r && !$inline(r.label)
                            ? {
                                  type: "linkReference",
                                  identifier: normalize(r.label),
                                  label: r.label,
                                  referenceType: r.referenceType,
                                  children: ctx.exportInline(n),
                              }
                            : ctx.next();
                    },
                },
                {
                    type: MarkdownImageNode,
                    $export: (n: MarkdownImageNode, ctx) => {
                        const r = $getState(n, reference);
                        return r && !$inline(r.label)
                            ? withImageSize(
                                  {
                                      type: "imageReference",
                                      identifier: normalize(r.label),
                                      label: r.label,
                                      referenceType: r.referenceType,
                                      alt: $getState(n, imageState).alt,
                                  },
                                  $getState(n, imageState)
                              )
                            : ctx.next();
                    },
                },
                {
                    type: TextNode,
                    $export: (n: TextNode, ctx) => {
                        const value = n.getTextContent();
                        if ($getState(n, citation))
                            return {
                                type: "footnoteReference",
                                label: value,
                                identifier: normalize(value),
                            };
                        if ($getState(n, literal)) return { type: "html", value };
                        if ($getState(n, escapedText)) return ctx.next();
                        return preserveMarkers(ctx.next() as PhrasingContent[]);
                    },
                },
                {
                    type: ParagraphNode,
                    $export: (n: ParagraphNode, ctx) => {
                        const value = n.getTextContent();
                        if (definitionStart.test(value)) {
                            const root = parseMarkdown(value);
                            if (
                                root.children.length === 1 &&
                                root.children[0]?.type === "definition"
                            )
                                return root.children[0];
                        }
                        return ctx.next();
                    },
                },
                {
                    type: MarkdownDefinitionNode,
                    $export: (n: MarkdownDefinitionNode, ctx) => {
                        const children = ctx.exportChildren(n) as BlockContent[];
                        const head = children[0];
                        const marker =
                            head?.type === "paragraph" ? head.children[0] : null;
                        if (marker?.type !== "text") return children;
                        const m = notePrefix.exec(marker.value);
                        if (!m) return children;
                        marker.value = marker.value.slice(m[0].length);
                        const label = m[1]!;
                        return {
                            type: "footnoteDefinition",
                            label,
                            identifier: normalize(label),
                            children,
                        };
                    },
                },
            ],
        }),
    ],
    register(editor) {
        return mergeRegister(
            editor.registerCommand(
                CLICK_COMMAND,
                (event) => {
                    if (!(event.target instanceof HTMLElement)) return false;
                    const el = event.target.closest<HTMLElement>(
                        "[data-markdown-citation]"
                    );
                    if (!el || !$getNearestNodeFromDOMNode(el)) return false;
                    const label = normalize(el.dataset.markdownCitation ?? "");
                    const note = $nodesOfType(MarkdownDefinitionNode).find(
                        (n) =>
                            normalize(notePrefix.exec(n.getTextContent())?.[1] ?? "") ===
                            label
                    );
                    if (!note) return false;
                    event.preventDefault();
                    note.selectEnd();
                    return true;
                },
                COMMAND_PRIORITY_HIGH
            ),
            editor.registerNodeTransform(RootNode, () => {
                for (const p of $nodesOfType(ParagraphNode)) {
                    if (p.getParent() instanceof MarkdownDefinitionNode) continue;
                    const first = p.getFirstChild();
                    if (
                        !first ||
                        !$isTextNode(first) ||
                        !notePrefix.test(first.getTextContent())
                    )
                        continue;
                    const note = new MarkdownDefinitionNode();
                    p.insertBefore(note);
                    note.append(p);
                }
                $refreshReferences();
            })
        );
    },
});
