import { MarkdownField } from "@homelab/ui";
import type { ComponentProps } from "react";

import { DashboardEditorReferences } from "./DashboardEditorReferences";

/** Load task, date and agent completions with the editor that uses them.
 * @returns The shared Markdown field with dashboard references and its original ref.
 */
export function DashboardMarkdownField(
    props: Omit<ComponentProps<typeof MarkdownField>, "editorPlugin">
) {
    return <MarkdownField {...props} editorPlugin={<DashboardEditorReferences />} />;
}
