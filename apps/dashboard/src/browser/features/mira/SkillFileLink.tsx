import { type ComponentProps, useContext } from "react";
import type { ExtraProps } from "react-markdown";

import { MarkdownDashboardLink } from "./MarkdownDashboardLink";
import { SkillNavigation } from "./skillNavigation";

/** Resolve bundled references against the current file, never the dashboard URL.
 * @param props - Sanitized Markdown anchor and its contents.
 * @returns A file action, a regular external link or plain text for a missing reference.
 */
export function SkillFileLink(props: ComponentProps<"a"> & ExtraProps) {
    const navigation = useContext(SkillNavigation);
    const href = props.href;
    if (!navigation || !href || href.startsWith("#") || URL.canParse(href))
        return <MarkdownDashboardLink {...props} />;
    const url = URL.parse(href, "https://package.invalid/" + navigation.file);
    const path = url?.pathname.slice(1);
    if (
        url?.origin !== "https://package.invalid" ||
        !path ||
        !navigation.files.some((entry) => entry.path === path)
    )
        return <>{props.children}</>;
    return (
        <button
            type="button"
            className="text-left font-medium text-accent-300 underline hover:text-accent-200"
            onClick={() => navigation.openFile(path)}
        >
            {props.children}
        </button>
    );
}
