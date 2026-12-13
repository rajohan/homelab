import type { ImageLayout } from "@homelab/markdown/imageLayout";
import { Image } from "lucide-react";
import { useState } from "react";

import { cn } from "../../lib/classNames";
import { Button } from "../Button/Button";
import { buttonStyles } from "../Button/buttonStyles";
import { markdownImageHost } from "./markdownImageHost";
import { markdownImageUrl } from "./markdownImageUrl";
import { useShownExternalImage } from "./useShownExternalImage";

/** Display local images and external HTTPS images without sending the dashboard referrer.
 * With `external="ask"` an image on another site is fetched only after the reader asks for it:
 * the request tells that site the text was read, and its address can carry data out, so text
 * written by an assistant that reads untrusted content must not trigger it by itself.
 * The placeholder of a withheld image follows the placement of the image: on its own line, in the
 * line of text, or, when the author chose "inline", in the line as a compact button.
 * With `actionAnchor` the placeholder only reserves the room of its button under that CSS anchor
 * name, for a caller that draws the button elsewhere, such as outside a link around the image.
 * @returns The image with its alternative text and title, a placeholder, or a labelled fallback.
 */
export function MarkdownImage({
    src = "",
    alt = "",
    title,
    width,
    layout = "auto",
    external = "show",
    actionAnchor,
    onUnavailable,
}: {
    readonly actionAnchor?: string | undefined;
    readonly onUnavailable?: (() => void) | undefined;
    readonly external?: "ask" | "show";
    readonly src?: string | undefined;
    readonly alt?: string | undefined;
    readonly width?: number | null | undefined;
    readonly layout?: ImageLayout;
    readonly title?: string | undefined;
}) {
    const [failed, setFailed] = useState("");
    const [shown, show] = useShownExternalImage(src);
    const host = external === "ask" ? markdownImageHost(src) : undefined;
    if (!markdownImageUrl(src) || failed === src)
        return (
            <span className="text-primary-400" title={title}>
                {alt || "Image unavailable"}
            </span>
        );
    if (host && !shown) {
        const compact = layout === "inline";
        return (
            <span
                title={compact ? `${alt || "External image"} · ${host}` : undefined}
                className={cn(
                    "markdown-image-placeholder max-w-full items-center rounded-lg border border-dashed border-primary-600 align-middle",
                    layout === "block" ? "flex w-fit" : "inline-flex",
                    compact ? "gap-2 px-2 py-1" : "flex-wrap gap-3 px-4 py-3"
                )}
            >
                <span className="flex min-w-0 items-center gap-3">
                    <Image
                        size={compact ? 18 : 22}
                        aria-hidden="true"
                        className="shrink-0 text-primary-400"
                    />
                    <span
                        className={
                            compact
                                ? "sr-only"
                                : "grid min-w-0 grid-cols-1 text-sm leading-5"
                        }
                    >
                        <span className="truncate text-primary-100">
                            {alt || "External image"}
                        </span>
                        <span className="wrap-anywhere whitespace-normal text-primary-400">
                            {host}
                        </span>
                    </span>
                </span>
                {actionAnchor ? (
                    <span
                        aria-hidden="true"
                        style={{ anchorName: actionAnchor }}
                        className={buttonStyles({
                            variant: "secondary",
                            size: "sm",
                            // Transparent, not hidden: nothing can be positioned by a hidden anchor.
                            className:
                                "pointer-events-none shrink-0 opacity-0 select-none",
                        })}
                    >
                        Show image
                    </span>
                ) : (
                    <Button
                        variant="secondary"
                        size="sm"
                        className="shrink-0"
                        aria-label={`Show image from ${host}`}
                        onClick={(event) => {
                            // A linked image sits inside its link, which must not be followed here.
                            event.preventDefault();
                            event.stopPropagation();
                            show();
                        }}
                    >
                        Show image
                    </Button>
                )}
            </span>
        );
    }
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
            onError={() => {
                setFailed(src);
                onUnavailable?.();
            }}
        />
    );
}
