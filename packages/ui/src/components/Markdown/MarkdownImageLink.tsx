import { type ComponentProps, useContext } from "react";
import type { ExtraProps } from "react-markdown";

import { MarkdownComponentsContext } from "./MarkdownContexts";
import { markdownImageHost } from "./markdownImageHost";
import { useShownExternalImage } from "./useShownExternalImage";

/** Render a link, except while it wraps an external image the reader has not chosen to show.
 * The placeholder for such an image holds a button, and a button inside a link is not
 * reliably reachable with a keyboard or a screen reader, so the link is left out until the
 * image is shown.
 * @param props - The anchor's attributes and its syntax tree node.
 * @returns The application's link, or its content alone while the image is withheld.
 */
export function MarkdownImageLink(props: ComponentProps<"a"> & ExtraProps) {
    const Link = useContext(MarkdownComponentsContext).a;
    const image = props.node?.children.find(
        (child) => child.type === "element" && child.tagName === "img"
    );
    const source = image?.type === "element" ? image.properties.src : undefined;
    const src = typeof source === "string" ? source : "";
    const [shown] = useShownExternalImage(src);
    if (src && markdownImageHost(src) && !shown) return <span>{props.children}</span>;
    if (Link && typeof Link !== "string") return <Link {...props} />;
    const { node: _node, children, ...anchor } = props;
    return <a {...anchor}>{children}</a>;
}
