import { LexicalExtensionComposer } from "@lexical/react/LexicalExtensionComposer";

import { markdownEditorExtension } from "./markdownEditorExtension";
import { MarkdownFieldInput, type MarkdownFieldProps } from "./MarkdownFieldInput";

/** Edit a Markdown string using the dashboard's shared chat and task input surface.
 * @returns The Lexical editor with the requested field appearance and keyboard behavior.
 */
export function MarkdownField(props: MarkdownFieldProps) {
    return (
        <LexicalExtensionComposer
            extension={markdownEditorExtension}
            contentEditable={null}
        >
            <MarkdownFieldInput {...props} />
        </LexicalExtensionComposer>
    );
}
