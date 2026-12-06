import type { ElementContent } from "hast";
import { type ComponentProps, useContext } from "react";
import type { ExtraProps } from "react-markdown";

import { MarkdownComponentsContext } from "./MarkdownContexts";
import { markdownImageHost } from "./markdownImageHost";
import { markdownImageUrl } from "./markdownImageUrl";
import { useShownExternalImages } from "./useShownExternalImage";

/** Find the external images below a node that are displayed behind a "Show image" button.
 * An image that cannot be displayed at all has no button and is left out.
 * @param nodes - Children of the link, at any depth.
 * @returns The addresses of those images.
 */
function askedImages(nodes: readonly ElementContent[]): string[] {
    return nodes.flatMap((node) => {
        if (node.type !== "element") return [];
        const src = node.tagName === "img" ? node.properties.src : undefined;
        return typeof src === "string" && markdownImageHost(src) && markdownImageUrl(src)
            ? [src]
            : askedImages(node.children);
    });
}

/** Render a link, except while it wraps an external image the reader has not chosen to show.
 * The placeholder for such an image holds a button, and a button inside a link is not
 * reliably reachable with a keyboard or a screen reader, so the link is left out until
 * every such image inside it is shown.
 * @param props - The anchor's attributes and its syntax tree node.
 * @returns The application's link, or its content alone while an image is withheld.
 */
export function MarkdownImageLink(props: ComponentProps<"a"> & ExtraProps) {
    const Link = useContext(MarkdownComponentsContext).a;
    const shown = useShownExternalImages(askedImages(props.node?.children ?? []));
    if (!shown) return <span>{props.children}</span>;
    if (Link && typeof Link !== "string") return <Link {...props} />;
    const { node: _node, children, ...anchor } = props;
    return <a {...anchor}>{children}</a>;
}
