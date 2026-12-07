import { type ImageSize, imageSize } from "@homelab/markdown/imageLayout";
import { $isLinkNode } from "@lexical/link";
import {
    $getNodeByKey,
    $getState,
    $setState,
    createState,
    DecoratorNode,
    type LexicalEditor,
    SKIP_DOM_SELECTION_TAG,
} from "lexical";
import type { ReactNode } from "react";

import { MarkdownEditableImage } from "./MarkdownEditableImage";

export const imageState = createState("markdownImage", {
    parse(value: unknown) {
        const image = value as Partial<{
            url: string;
            alt: string;
            title: string;
            layout: ImageSize["layout"];
            width: number | null;
        }> | null;
        return {
            ...imageSize(image?.layout, image?.width),
            url: typeof image?.url === "string" ? image.url : "",
            alt: typeof image?.alt === "string" ? image.alt : "",
            title: typeof image?.title === "string" ? image.title : "",
        };
    },
});

/** Inline Markdown image retaining the original destination, alternative text and title. */
export class MarkdownImageNode extends DecoratorNode<ReactNode> {
    /** Register the node and its serializable Markdown image data.
     * @returns The Lexical node registration.
     */
    override $config() {
        return this.config("markdown-image", {
            extends: DecoratorNode,
            stateConfigs: [imageState],
        });
    }
    /** Create the inline host for the shared image view.
     * @returns Its inline DOM element.
     */
    override createDOM() {
        return document.createElement("span");
    }
    /** Reuse the host while React updates the image.
     * @returns False to retain the host element.
     */
    override updateDOM() {
        return false;
    }
    /** Return alternative text for selection and plain-text copying.
     * @returns The original alternative text.
     */
    override getTextContent() {
        return $getState(this, imageState).alt;
    }
    /** Render the same image component as saved messages.
     * @param editor - Editor receiving changes to the image settings.
     * @returns The interactive image.
     */
    override decorate(editor: LexicalEditor) {
        const key = this.getKey();
        return (
            <MarkdownEditableImage
                image={$getState(this, imageState)}
                linked={this.getParents().some((parent) => $isLinkNode(parent))}
                onChange={(size) => {
                    // Leave the caret and the focus alone: the change comes from a control
                    // of the image, which must keep the focus for the next key press.
                    editor.update(
                        () => {
                            const node = $getNodeByKey(key);
                            if (node instanceof MarkdownImageNode && editor.isEditable())
                                $setState(node, imageState, (value) => ({
                                    ...value,
                                    ...size,
                                }));
                        },
                        { tag: SKIP_DOM_SELECTION_TAG }
                    );
                }}
            />
        );
    }
}

/** Create an image with Markdown metadata for editing and storage.
 * @param url - Markdown destination.
 * @param alt - Alternative text.
 * @param title - Optional image title.
 * @param size - Validated placement and optional display width.
 * @returns An inline image node.
 */
export function $makeMarkdownImage(
    url: string,
    alt?: string | null,
    title?: string | null,
    size = imageSize(null, null)
) {
    return $setState(new MarkdownImageNode(), imageState, {
        ...size,
        url,
        alt: alt ?? "",
        title: title ?? "",
    });
}
