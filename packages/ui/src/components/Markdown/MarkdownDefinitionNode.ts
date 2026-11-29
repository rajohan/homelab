import { ElementNode } from "lexical";

/** A footnote body holds ordinary editable blocks, with its editable label in the first paragraph. */
export class MarkdownDefinitionNode extends ElementNode {
    /** Register the footnote block.
     * @returns The registered Lexical block definition. */
    override $config() {
        return this.config("markdown-footnote-definition", { extends: ElementNode });
    }
    /** Create the note body.
     * @returns A container for editable paragraphs, lists and other footnote content. */
    override createDOM() {
        const el = document.createElement("div");
        el.className = "markdown-note-definition";
        return el;
    }
    /** Reuse the existing element.
     * @returns False so the editable DOM and selection survive updates. */
    override updateDOM() {
        return false;
    }
    /** Keep nested blocks inside the note.
     * @returns True to allow normal paragraph editing inside a footnote. */
    override isShadowRoot(): true {
        return true;
    }
}
