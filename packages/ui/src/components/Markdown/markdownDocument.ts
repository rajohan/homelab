import { dashboardMentions } from "@homelab/markdown/mentions";
import type { Root } from "hast";
import rehypeRaw from "rehype-raw";
import rehypeSanitize, { defaultSchema } from "rehype-sanitize";
import type { PluggableList } from "unified";
import { visit } from "unist-util-visit";

/** Scope sanitized footnote IDs to the message, including when several messages use the same note.
 * @param prefix - Mounted viewer identifier.
 * @returns A tree transformer that keeps links within this viewer.
 */
function scopedAnchors(prefix: string) {
    return (tree: Root) => {
        const ids = new Map<string, string>();
        visit(tree, "element", (el) => {
            const id = el.properties.id;
            if (typeof id !== "string") return;
            const scoped = prefix + "-" + id;
            ids.set(id.replace(/^user-content-/, ""), scoped);
            el.properties.id = scoped;
        });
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
                    (v) => ids.get(String(v)) ?? v
                );
        });
    };
}
/** Configure safe document rendering, including local footnote targets.
 * @param prefix - Mounted viewer identifier.
 * @returns HTML processing plugins in execution order.
 */
export function markdownHtmlPlugins(prefix: string): PluggableList {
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
        [scopedAnchors, prefix],
        dashboardMentions,
    ];
}
