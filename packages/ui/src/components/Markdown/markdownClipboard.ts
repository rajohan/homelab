// The clipboard of some systems hands plain text back with other line ends than were written.
function lines(value: string) {
    return value.replaceAll("\r\n", "\n");
}

/** Read the Markdown that a copy from a Markdown field put in its HTML.
 * A page can put anything on the clipboard, so a copy carries Markdown and never editor
 * nodes: what is pasted is read exactly like Markdown that was typed.
 * The Markdown is used only when it stands for the whole clipboard: the HTML holds one such
 * element, and the plain text beside it is the plain text of that same copy. HTML that was
 * pasted somewhere else and copied again with other content is not, and is left to its text.
 * @param html - The `text/html` flavour of the clipboard.
 * @param text - The `text/plain` flavour of the clipboard.
 * @returns The Markdown of the copied selection, or null for any other clipboard.
 */
export function copiedMarkdown(html: string, text: string) {
    if (!html.includes("data-markdown-field-source")) return null;
    const carriers = new DOMParser()
        .parseFromString(html, "text/html")
        .querySelectorAll<HTMLElement>("[data-markdown-field-source]");
    const copy = carriers.length === 1 ? carriers[0]?.dataset : undefined;
    return copy?.markdownFieldSource &&
        copy.markdownFieldText !== undefined &&
        lines(copy.markdownFieldText) === lines(text)
        ? copy.markdownFieldSource
        : null;
}
