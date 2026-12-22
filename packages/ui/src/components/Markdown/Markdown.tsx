import { imageSize } from "@homelab/markdown/imageLayout";
import { markdownPlugins } from "@homelab/markdown/syntax";
import type { Root } from "mdast";
import { useContext, useId } from "react";
import ReactMarkdown from "react-markdown";

import { MarkdownCodeBlock } from "./MarkdownCodeBlock";
import { markdownContentStyles } from "./markdownContentStyles";
import { MarkdownComponentsContext } from "./MarkdownContexts";
import { markdownHtmlPlugins } from "./markdownDocument";
import { MarkdownImage } from "./MarkdownImage";
import { MarkdownImageLink } from "./MarkdownImageLink";

/**
 * Render untrusted Markdown with sanitized markup and responsive images.
 * @returns A responsive document using the shared typography and surface colors.
 */
export function Markdown({
    children,
    tone = "default",
    compact = false,
    externalImages = "show",
    sourceLine,
}: {
    /** Use "ask" for text the reader did not write, such as an assistant's reply. */
    readonly externalImages?: "ask" | "show";
    /** Raw Markdown or a page of an already parsed document with its reference definitions. */
    readonly children: string | Root;
    readonly compact?: boolean;
    /** One-based source line to mark for an in-document search result. */
    readonly sourceLine?: number;
    readonly tone?: "default" | "onAccent";
}) {
    const id = useId();
    const components = useContext(MarkdownComponentsContext);
    const source = typeof children === "string" ? children : "";
    const common = {
        // A selected page still passes through the usual transforms and HTML sanitizer.
        remarkPlugins:
            typeof children === "string"
                ? markdownPlugins
                : [() => () => structuredClone(children), ...markdownPlugins],
        rehypePlugins: markdownHtmlPlugins(id, sourceLine),
    };
    if (compact)
        return (
            <ReactMarkdown
                {...common}
                allowedElements={["p", "br"]}
                unwrapDisallowed
                components={{
                    p: ({ children }) => <span className="block">{children}</span>,
                }}
            >
                {source}
            </ReactMarkdown>
        );
    return (
        <div className={markdownContentStyles(tone)}>
            <ReactMarkdown
                {...common}
                components={{
                    ...components,
                    ...(externalImages === "ask" && { a: MarkdownImageLink }),
                    pre: MarkdownCodeBlock,
                    img: ({ src, alt, title, node }) => (
                        <MarkdownImage
                            {...imageSize(
                                node?.properties.dataImageLayout,
                                node?.properties.width
                            )}
                            external={externalImages}
                            src={typeof src === "string" ? src : undefined}
                            alt={alt}
                            title={title}
                        />
                    ),
                }}
            >
                {source}
            </ReactMarkdown>
        </div>
    );
}
