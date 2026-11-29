import type { ComponentProps } from "react";
import type { ExtraProps } from "react-markdown";

import { useTaskReferences, ValidTaskNumbers } from "./useTaskReferences";

/** Share one validation result among all task links in the parsed Markdown document.
 * @returns The reference scope for generated groups, or the author's ordinary div.
 */
export function MarkdownTaskScope({
    node,
    children,
    ...props
}: ComponentProps<"div"> & ExtraProps) {
    const key = node?.data?.taskReferences;
    const numbers = useTaskReferences(typeof key === "string" ? key : "");
    return typeof key === "string" ? (
        <ValidTaskNumbers value={numbers}>{children}</ValidTaskNumbers>
    ) : (
        <div {...props}>{children}</div>
    );
}
