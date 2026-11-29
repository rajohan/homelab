/** Expose the visible screen's height and vertical offset to a viewport-sized layout.
 * @param element - The page or overlay receiving the CSS properties.
 * @returns Listener cleanup when a touch viewport is available.
 */
export function trackVisualViewport(element: HTMLElement | null) {
    const viewport = element?.ownerDocument.defaultView?.visualViewport;
    if (!element || !viewport || !globalThis.matchMedia("(pointer: coarse)").matches)
        return;
    const sync = () => {
        if (viewport.scale !== 1 || viewport.height <= 0) return;
        const input = element.ownerDocument.activeElement;
        if (
            input instanceof HTMLElement &&
            input.isContentEditable &&
            element.contains(input)
        ) {
            const frame = input.closest<HTMLElement>("[data-editor-frame]");
            // Keep the last usable layout while the keyboard animates through a height
            // too small to display the controls and even one line of text.
            const line = Number(getComputedStyle(input).lineHeight.replace("px", ""));
            if (frame && viewport.height < frame.offsetHeight - input.offsetHeight + line)
                return;
        }
        element.style.setProperty("--visual-top", `${viewport.offsetTop}px`);
        element.style.setProperty("--visual-height", `${viewport.height}px`);
    };
    sync();
    viewport.addEventListener("resize", sync);
    viewport.addEventListener("scroll", sync);
    return () => {
        viewport.removeEventListener("resize", sync);
        viewport.removeEventListener("scroll", sync);
    };
}
