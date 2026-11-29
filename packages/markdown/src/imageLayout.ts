import type { Html, Image, ImageReference, Root } from "mdast";
import { visit } from "unist-util-visit";

export type ImageLayout = "auto" | "inline" | "block";
export type ImageSize = { layout: ImageLayout; width: number | null };

/** Validate presentation supplied by Markdown or the editor.
 * @param layout - Requested placement.
 * @param width - Optional width in CSS pixels.
 * @returns Only supported placement and bounded integral widths.
 */
export function imageSize(layout: unknown, width: unknown): ImageSize {
    const pixels = typeof width === "string" ? Number(width) : width;
    return {
        layout: layout === "block" || layout === "inline" ? layout : "auto",
        width:
            typeof pixels === "number" &&
            Number.isInteger(pixels) &&
            pixels >= 1 &&
            pixels <= 4096
                ? pixels
                : null,
    };
}

/** Retain ordinary Markdown image and reference syntax alongside optional presentation.
 * @param image - Original image or reference, including alternative text and title.
 * @param size - Settings selected by the author.
 * @returns Portable Markdown image plus an optional invisible dashboard annotation.
 */
export function withImageSize(
    image: Image | ImageReference,
    size: ImageSize
): (Image | ImageReference | Html)[] {
    if (size.layout === "auto" && size.width === null) return [image];
    return [
        image,
        {
            type: "html",
            value:
                "<!-- image: " +
                size.layout +
                (size.width ? " " + size.width : "") +
                " -->",
        },
    ];
}

export const imageLayoutSyntax = {
    transforms: [
        (root: Root) => {
            visit(root, (node, index, parent) => {
                if (
                    (node.type !== "image" && node.type !== "imageReference") ||
                    !parent ||
                    index === undefined
                )
                    return;
                const next = parent.children[index + 1];
                if (next?.type !== "html") return;
                const match = /^<!-- image: (auto|inline|block)(?: (\d{1,4}))? -->$/.exec(
                    next.value
                );
                if (!match) return;
                const { layout, width } = imageSize(match[1], match[2]);
                node.data ??= {};
                node.data.hProperties = {
                    ...node.data.hProperties,
                    dataImageLayout: layout,
                    ...(width ? { width } : {}),
                };
                parent.children.splice(index + 1, 1);
            });
        },
    ],
};
