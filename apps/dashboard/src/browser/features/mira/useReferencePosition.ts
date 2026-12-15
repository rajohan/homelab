import { followAnchor } from "@homelab/ui";
import { useLayoutEffect } from "react";

/** Measure a highlighted text span in its current editor viewport.
 * @param span - Text and offsets captured after Lexical reconciled the document.
 * @returns A DOM range for hit testing and positioning, or null if the editor replaced the text.
 */
export function measureReference(span: StaticRange): Range | null {
    const text = span.startContainer;
    if (!(text instanceof Text) || !text.isConnected || span.endOffset > text.length)
        return null;
    const range = text.ownerDocument.createRange();
    range.setStart(text, span.startOffset);
    range.setEnd(text, span.endOffset);
    return range;
}

/** Keep a saved link, editable range or typeahead selection inside the visible viewport.
 * @param root - Link or editor containing the reference.
 * @param panel - Active preview, or null while suggestions are closed.
 * @param source - Text range, live caret, or the link itself.
 */
export function useReferencePosition(
    root: HTMLElement | null,
    panel: HTMLElement | null,
    source: StaticRange | "caret" | "link"
) {
    useLayoutEffect(() => {
        if (!root || !panel) return;
        return followAnchor(root, panel, "top start", () => {
            if (source === "link") return root;
            if (source !== "caret") return measureReference(source) ?? root;
            const selection = root.ownerDocument.getSelection();
            return selection?.rangeCount && root.contains(selection.focusNode)
                ? selection.getRangeAt(0)
                : root;
        });
    }, [root, panel, source]);
}
