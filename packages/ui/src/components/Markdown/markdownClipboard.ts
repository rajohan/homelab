// The Markdown of the latest copies made on this page, by the identifier in their HTML.
const copies = new Map<string, { source: string; text: string }>();

// The clipboard of some systems hands plain text back with other line ends than were written.
function lines(value: string) {
    return value.replaceAll("\r\n", "\n");
}

/** Remember the Markdown of a copy from a Markdown field and name it in the copied HTML.
 * The Markdown stays on this page: the clipboard only carries an identifier that nothing
 * else can issue, so another page cannot make a paste insert Markdown of its choosing.
 * A few copies are remembered, because dragging a selection makes one as well.
 * @param source - Markdown of the copied selection.
 * @param text - Plain text that the same copy writes.
 * @returns An element that shows nothing, to append to the HTML of the copy.
 */
export function copyMarker(source: string, text: string) {
    const id = crypto.randomUUID();
    copies.set(id, { source, text });
    for (const old of copies.keys()) {
        if (copies.size <= 4) break;
        copies.delete(old);
    }
    const marker = document.createElement("span");
    marker.dataset.markdownFieldCopy = id;
    return marker.outerHTML;
}

/** Find the Markdown of a copy made from a Markdown field on this page.
 * It is used only when the clipboard is that copy and nothing else: the HTML names exactly
 * one copy, this page made it, and the plain text beside it is the plain text of that copy.
 * Every other clipboard, also a copy from another tab or from before a reload, is left to
 * its plain text.
 * @param html - The `text/html` flavour of the clipboard.
 * @param text - The `text/plain` flavour of the clipboard.
 * @returns The Markdown of the copied selection, or null for any other clipboard.
 */
export function copiedMarkdown(html: string, text: string) {
    if (!html.includes("data-markdown-field-copy")) return null;
    const markers = new DOMParser()
        .parseFromString(html, "text/html")
        .querySelectorAll<HTMLElement>("[data-markdown-field-copy]");
    const copy =
        markers.length === 1
            ? copies.get(markers[0]?.dataset.markdownFieldCopy ?? "")
            : undefined;
    return copy && lines(copy.text) === lines(text) ? copy.source : null;
}
