import type { ImageLayout } from "@homelab/markdown/imageLayout";
import { useState } from "react";

import { markdownImageHost } from "./markdownImageHost";
import { markdownImageUrl } from "./markdownImageUrl";

/** Display local images at once and external HTTPS images only after the reader asks for them.
 * Fetching an image tells its host that the text was read, and the address can carry data out,
 * so text written or influenced by someone else must not trigger that request by itself.
 * @returns The image with its alternative text and title, a load control, or a labelled fallback.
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
    const [allowed, setAllowed] = useState("");
    const host = markdownImageHost(src);
    if (!markdownImageUrl(src) || failed === src)
        return (
            <span className="text-primary-400" title={title}>
                {alt || "Image unavailable"}
            </span>
        );
    if (host && allowed !== src)
        return (
            <button
                type="button"
                className="cursor-pointer text-primary-300 underline underline-offset-2 hover:text-primary-100"
                title={src}
                onClick={(event) => {
                    // A linked image sits inside its link, which must not be followed here.
                    event.preventDefault();
                    event.stopPropagation();
                    setAllowed(src);
                }}
            >
                {`Load image from ${host}${alt ? `: ${alt}` : ""}`}
            </button>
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
