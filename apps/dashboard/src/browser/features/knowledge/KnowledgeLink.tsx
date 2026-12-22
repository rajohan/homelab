import { Link } from "@tanstack/react-router";
import { type ComponentProps, useContext } from "react";
import type { ExtraProps } from "react-markdown";

import { MarkdownDashboardLink } from "../mira/MarkdownDashboardLink";
import { Manuals, released } from "./manuals";

/** Open relative manual links in Knowledge. Other repository paths stay pinned to the release.
 * @param props - An already sanitized Markdown anchor.
 * @returns A page link, original external link or unlinked text.
 */
export function KnowledgeLink(props: ComponentProps<"a"> & ExtraProps) {
    const files = useContext(Manuals);
    const href = props.href;
    if (!href || href.startsWith("/") || URL.canParse(href))
        return <MarkdownDashboardLink {...props} />;
    const anchor = props.node?.properties;
    if (
        href.startsWith("#") &&
        (anchor?.dataFootnoteRef !== undefined ||
            anchor?.dataFootnoteBackref !== undefined)
    )
        return (
            <MarkdownDashboardLink
                {...props}
                onClick={(event) => {
                    // Keep the active Knowledge view in the URL hash.
                    event.preventDefault();
                    const target = event.currentTarget
                        .closest(".markdown-content")
                        ?.querySelector<HTMLElement>(
                            `[id="${CSS.escape(href.slice(1))}"]`
                        );
                    if (!target) return;
                    if (target.tagName === "LI") target.tabIndex = -1;
                    target.focus({ preventScroll: true });
                    target.scrollIntoView({ block: "nearest" });
                }}
            />
        );
    const path = URL.parse(href, "https://source.invalid/docs/");
    if (path?.origin !== "https://source.invalid") return <>{props.children}</>;
    const file = path.pathname.slice(1);
    const id = files.get(href.startsWith("#") ? "" : file);
    let section: string | undefined;
    if (path.hash) {
        try {
            section = decodeURIComponent(path.hash.slice(1));
        } catch {
            return <>{props.children}</>;
        }
        if (section.length > 350) return <>{props.children}</>;
    }
    if (id)
        return (
            <Link
                to="/knowledge"
                search={{ page: id, ...(section && { section }) }}
                hash={true}
                resetScroll={false}
                hashScrollIntoView={false}
            >
                {props.children}
            </Link>
        );
    if (files.size === 1) return <MarkdownDashboardLink {...props} />;
    return (
        <a href={released + file + path.hash} target="_blank" rel="noreferrer">
            {props.children}
        </a>
    );
}
