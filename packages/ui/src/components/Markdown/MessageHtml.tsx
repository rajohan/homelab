import { imageSize } from "@homelab/markdown/imageLayout";
import type { Element, Root, RootContent } from "hast";
import { createElement, type ReactNode } from "react";
import rehypeRaw from "rehype-raw";
import rehypeSanitize from "rehype-sanitize";
import { unified } from "unified";

import { EmptyState } from "../EmptyState/EmptyState";
import { markdownContentStyles } from "./markdownContentStyles";
import { MarkdownImage } from "./MarkdownImage";
import { MarkdownImageLink } from "./MarkdownImageLink";

// Parse a fragment without creating a browser document. Nothing supplied by
// the sender can load while parsing, including image srcsets and stylesheets.
const reader = unified()
    .use(rehypeRaw)
    .use(rehypeSanitize, {
        tagNames: [
            "a",
            "b",
            "blockquote",
            "br",
            "caption",
            "code",
            "dd",
            "del",
            "div",
            "dl",
            "dt",
            "em",
            "h1",
            "h2",
            "h3",
            "h4",
            "h5",
            "h6",
            "hr",
            "i",
            "img",
            "li",
            "mark",
            "ol",
            "p",
            "pre",
            "s",
            "small",
            "span",
            "strong",
            "sub",
            "sup",
            "table",
            "tbody",
            "td",
            "tfoot",
            "th",
            "thead",
            "tr",
            "u",
            "ul",
        ],
        attributes: {
            a: ["href"],
            img: [
                "src",
                "alt",
                "width",
                ["style", "display:block", "display:inline-block"],
            ],
            ol: ["start"],
            table: [["role", "presentation", "none"]],
        },
        strip: [
            "script",
            "style",
            "form",
            "iframe",
            "object",
            "embed",
            "template",
            "svg",
            "math",
            "audio",
            "video",
            "title",
            "noscript",
            "head",
        ],
    });

function destination(value: unknown, image = false) {
    const url = typeof value === "string" ? URL.parse(value) : null;
    if (
        !url ||
        url.username ||
        url.password ||
        url.origin === globalThis.location?.origin
    )
        return null;
    if (
        url.protocol === "https:" ||
        (!image && ["http:", "mailto:"].includes(url.protocol))
    )
        return url.href;
    return null;
}

function elements(node: Element) {
    return node.children.filter((child) => child.type === "element");
}

// Mail templates nest tables for spacing. Keep captions, headers and data grids
// intact, even when they sit inside a layout cell.
function layoutCells(table: Element) {
    const sections = elements(table);
    if (sections.some((part) => part.tagName !== "tbody")) return;
    const rows = sections.flatMap((section) => elements(section));
    if (rows.some((row) => row.tagName !== "tr")) return;
    const cells = rows.flatMap((row) => elements(row));
    if (cells.some((cell) => cell.tagName !== "td")) return;
    const content = cells.filter((cell) =>
        cell.children.some((child) => child.type !== "text" || child.value.trim())
    );
    const role = table.properties.role;
    if (content.length > 1 && role !== "presentation" && role !== "none") return;
    return content;
}

function documentBody(source: string) {
    const tree: Root = { type: "root", children: [{ type: "raw", value: source }] };
    const body = reader.runSync(tree);
    let visible = false;
    function render(node: RootContent, depth: number, key: number): ReactNode {
        if (depth > 64) throw new Error("Message markup is too deeply nested.");
        if (node.type === "text") {
            if (node.value.trim()) visible = true;
            return node.value;
        }
        if (node.type !== "element") return null;
        const { tagName, properties } = node;
        if (tagName === "table") {
            const cells = layoutCells(node);
            // Count the skipped tbody and tr toward the original depth limit.
            if (cells)
                return cells.map((cell, i) =>
                    render({ ...cell, tagName: "div" }, depth + 3, i)
                );
        }
        if (tagName === "img") {
            const src = destination(properties.src, true);
            // An enclosing image link looks up consent in this same parsed tree.
            // Match its key to the URL used by the image button.
            properties.src = src ?? undefined;
            const alt = typeof properties.alt === "string" ? properties.alt : "";
            // Convert only the two display hints emitted by the mail renderer.
            // Never pass an HTML style or any other sender attributes to React.
            let layout = "auto";
            if (properties.style === "display:block") layout = "block";
            if (properties.style === "display:inline-block") layout = "inline";
            if (src || alt) visible = true;
            return src ? (
                <MarkdownImage
                    key={key}
                    external="ask"
                    src={src}
                    alt={alt}
                    {...imageSize(layout, properties.width)}
                />
            ) : (
                alt
            );
        }
        if (tagName === "hr" || tagName === "br") return createElement(tagName, { key });
        const children = node.children.map((child, i) => render(child, depth + 1, i));
        if (tagName === "a") {
            const href = destination(properties.href);
            return href ? (
                <MarkdownImageLink
                    key={key}
                    node={node}
                    href={href}
                    title={href}
                    target="_blank"
                    rel="noopener noreferrer"
                >
                    {children}
                </MarkdownImageLink>
            ) : (
                children
            );
        }
        // Never spread sender-controlled attributes onto React elements.
        const start =
            tagName === "ol" && typeof properties.start === "number"
                ? properties.start
                : undefined;
        return createElement(tagName, { key, start }, children);
    }
    const content = body.children.map((node, i) => render(node, 0, i));
    return visible ? content : null;
}

/** Display a passive HTML message using shared typography and opt-in external images.
 * @param props - The bounded, untrusted message body and optional plain-text fallback.
 * @returns Readable formatting, or the fallback when no safe content could be shown.
 */
export function MessageHtml({
    children,
    fallback,
}: {
    readonly children: string;
    readonly fallback?: ReactNode;
}) {
    let body;
    try {
        body = documentBody(children);
    } catch {
        body = null;
    }
    if (!body) return fallback ?? <EmptyState message="No readable message text." />;
    return (
        <div className={`${markdownContentStyles()} [&_table]:text-base`} dir="auto">
            {body}
        </div>
    );
}
