import { LexicalExtensionComposer } from "@lexical/react/LexicalExtensionComposer";
import type { ReactNode } from "react";

import { Fieldset } from "../Form/Fieldset";
import { markdownEditorExtension } from "./markdownEditorExtension";
import { MarkdownFieldInput, type MarkdownFieldProps } from "./MarkdownFieldInput";

/** Edit a Markdown string using the dashboard's shared chat and task input surface.
 * @returns The Lexical editor with the requested field appearance and keyboard behavior.
 */
export function MarkdownField({
    hideLabel = false,
    description,
    ...props
}: MarkdownFieldProps & {
    readonly hideLabel?: boolean;
    readonly description?: ReactNode;
}) {
    const editor = (
        <LexicalExtensionComposer
            extension={markdownEditorExtension}
            contentEditable={null}
        >
            <MarkdownFieldInput {...props} />
        </LexicalExtensionComposer>
    );
    if (props.chat || hideLabel) return editor;
    return (
        <Fieldset
            legend={props.label}
            description={description}
            disabled={props.disabled ?? false}
        >
            {editor}
        </Fieldset>
    );
}
