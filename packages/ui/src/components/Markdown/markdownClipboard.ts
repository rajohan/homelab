/** Read the Markdown that a copy from a Markdown field put in its HTML.
 * A page can put anything on the clipboard, so a copy carries Markdown and never editor
 * nodes: what is pasted is read exactly like Markdown that was typed.
 * @param html - The `text/html` flavour of the clipboard.
 * @returns The Markdown of the copied selection, or null for HTML from anywhere else.
 */
export function copiedMarkdown(html: string) {
    if (!html.includes("data-markdown-field-source")) return null;
    return (
        new DOMParser()
            .parseFromString(html, "text/html")
            .querySelector<HTMLElement>("[data-markdown-field-source]")?.dataset
            .markdownFieldSource ?? null
    );
}
