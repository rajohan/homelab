import { dashboardMentions } from "@homelab/markdown/mentions";
import type { Element, Root } from "hast";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { defaultSchema } from "rehype-sanitize";
import type { PluggableList } from "unified";
import { visit } from "unist-util-visit";

/** Scope sanitized footnote IDs to the message, including when several messages use the same note.
 * @param prefix - Mounted viewer identifier.
 * @param sourceLine - Mark the innermost block at this source position when searching.
 * @returns A tree transformer that keeps links within this viewer.
 */
function scopedAnchors(prefix: string, sourceLine?: number) {
    return (tree: Root) => {
        const ids = new Map<string, string>();
        let hit: Element | undefined;
        visit(tree, "element", (el) => {
            if (
                sourceLine &&
                el.position &&
                el.position.start.line <= sourceLine &&
                el.position.end.line >= sourceLine &&
                /^(?:p|li|tr|pre|h[1-6])$/.test(el.tagName)
            )
                hit = el;
            const id = el.properties.id;
            if (typeof id !== "string") return;
            const scoped = prefix + "-" + id;
            ids.set(id.replace(/^user-content-/, ""), scoped);
            el.properties.id = scoped;
        });
        if (sourceLine && hit?.position)
            hit.properties.dataSourceLine = sourceLine - hit.position.start.line + 1;
        visit(tree, "element", (el) => {
            const href = el.properties.href;
            if (typeof href === "string" && href.startsWith("#")) {
                const dest = ids.get(href.slice(1));
                if (dest) el.properties.href = "#" + dest;
            } else if (el.tagName === "a" && typeof href === "string") {
                const page = globalThis.location;
                const url = URL.parse(href, page?.href);
                if (
                    url &&
                    (url.protocol === "https:" || url.protocol === "http:") &&
                    url.origin !== page?.origin
                ) {
                    el.properties.target = "_blank";
                    el.properties.rel = ["noopener", "noreferrer"];
                }
            }
            if (Array.isArray(el.properties.ariaDescribedBy))
                el.properties.ariaDescribedBy = el.properties.ariaDescribedBy.map(
                    (v) => ids.get(String(v).replace(/^user-content-/, "")) ?? v
                );
        });
    };
}
/** Configure safe document rendering, including local footnote targets.
 * @param prefix - Mounted viewer identifier.
 * @param sourceLine - Optional line to locate in the sanitized document.
 * @returns HTML processing plugins in execution order.
 */
export function markdownHtmlPlugins(prefix: string, sourceLine?: number): PluggableList {
    return [
        rehypeRaw,
        [
            rehypeSanitize,
            {
                ...defaultSchema,
                tagNames: [
                    ...(defaultSchema.tagNames ?? []).filter(
                        (tag) => tag !== "source" && tag !== "picture"
                    ),
                    "mark",
                    "u",
                ],
                attributes: {
                    ...defaultSchema.attributes,
                    img: [
                        ...(defaultSchema.attributes?.img ?? []),
                        ["dataImageLayout", "auto", "inline", "block"],
                        "width",
                    ],
                },
                strip: ["script", "style", "iframe", "object", "template"],
            },
        ],
        [scopedAnchors, prefix, sourceLine],
        dashboardMentions,
    ];
}
