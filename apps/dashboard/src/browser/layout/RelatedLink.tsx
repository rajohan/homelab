import { Link } from "@tanstack/react-router";
import type { ComponentProps } from "react";

import { type Detail, useDetailLink } from "./detailLink";

/** Bind at the link itself so an inspector's own actions open inside that inspector.
 * @param props - Record to inspect and the anchor's presentation.
 * @returns A bookmarkable link with local navigation for plain clicks.
 */
export function RelatedLink({
    detail,
    ...props
}: Pick<
    ComponentProps<"a">,
    "title" | "aria-label" | "children" | "className" | "ref"
> & { readonly detail: Detail }) {
    const link = useDetailLink();
    return <Link {...props} {...link(detail)} />;
}
