import { type ComponentProps, useContext } from "react";
import type { ExtraProps } from "react-markdown";

import { ReferenceLink } from "./ReferenceLink";
import { ValidTaskNumbers } from "./useTaskReferences";

/** Use the dashboard's navigable hover cards for references produced by the shared Markdown renderer.
 * @returns A regular anchor or an interactive task or date reference.
 */
export function MarkdownDashboardLink({
    node,
    children,
    ...props
}: ComponentProps<"a"> & ExtraProps) {
    const type = node?.properties.dataDashboardReference;
    const tasks = useContext(ValidTaskNumbers);
    if ((type === "task" || type === "day") && props.href) {
        const value = props.href.split("=")[1];
        if (value && type === "task" && !tasks.has(Number(value))) return <>{children}</>;
        if (value)
            return (
                <ReferenceLink kind={type} value={value}>
                    {children}
                </ReferenceLink>
            );
    }
    return <a {...props}>{children}</a>;
}
