import type { ImageLayout } from "@homelab/markdown/imageLayout";
import { useState } from "react";

import { markdownImageUrl } from "./markdownImageUrl";

/** Display local images and external HTTPS images without sending the dashboard referrer.
 * @returns The image with its alternative text and title, or a labelled fallback.
 */
export function MarkdownImage({
    src = "",
    alt = "",
    title,
    width,
    layout = "auto",
}: {
    readonly src?: string | undefined;
    readonly alt?: string | undefined;
    readonly width?: number | null | undefined;
    readonly layout?: ImageLayout;
    readonly title?: string | undefined;
}) {
    const [failed, setFailed] = useState("");
    if (!markdownImageUrl(src) || failed === src)
        return (
            <span className="text-primary-400" title={title}>
                {alt || "Image unavailable"}
            </span>
        );
    return (
        <img
            src={src}
            alt={alt}
            title={title}
            width={width ?? undefined}
            data-image-layout={layout}
            loading="lazy"
            referrerPolicy="no-referrer"
            className="markdown-image h-auto max-w-full rounded object-contain align-middle"
            onError={() => setFailed(src)}
        />
    );
}
