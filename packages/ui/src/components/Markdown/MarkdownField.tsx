import { LexicalExtensionComposer } from "@lexical/react/LexicalExtensionComposer";
import type { ReactNode } from "react";

import { Fieldset } from "../Form/Fieldset";
import { MarkdownExternalImagesContext } from "./MarkdownContexts";
import { markdownEditorExtension } from "./markdownEditorExtension";
import { MarkdownFieldInput, type MarkdownFieldProps } from "./MarkdownFieldInput";

/** Edit a Markdown string using the dashboard's shared chat and task input surface.
 * With `externalImages="ask"`, for text the operator did not write, an image on another site
 * that was already in the text is fetched only after the operator asks for it.
 * @returns The Lexical editor with the requested field appearance and keyboard behavior.
 */
export function MarkdownField({
    hideLabel = false,
    description,
    externalImages = "show",
    ...props
}: MarkdownFieldProps & {
    readonly hideLabel?: boolean;
    readonly description?: ReactNode;
    readonly externalImages?: "ask" | "show";
}) {
    const editor = (
        <MarkdownExternalImagesContext value={externalImages}>
            <LexicalExtensionComposer
                extension={markdownEditorExtension}
                contentEditable={null}
            >
                <MarkdownFieldInput {...props} />
            </LexicalExtensionComposer>
        </MarkdownExternalImagesContext>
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
