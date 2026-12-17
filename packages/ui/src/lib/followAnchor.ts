export type Placement = "bottom end" | "bottom start" | "top start";

/** Keep a floating panel beside its trigger or text range, including above the on-screen keyboard.
 * @param button - Stable control or editor to observe for layout changes.
 * @param panel - Visible, fixed-position surface.
 * @param anchor - Preferred side and alignment when there is room.
 * @param reference - Resolve a moving text range or link in the observed editor.
 * @returns Cleanup for observers, listeners and pending layout work.
 */
export function followAnchor(
    button: HTMLElement,
    panel: HTMLElement,
    anchor: Placement,
    reference?: () => Element | Range
) {
    const document = button.ownerDocument;
    const view = window.visualViewport;
    let frame = 0;
    function place() {
        cancelAnimationFrame(frame);
        frame = 0;
        const box = (reference?.() ?? button).getBoundingClientRect();
        const top = (view?.offsetTop ?? 0) + 8;
        const left = (view?.offsetLeft ?? 0) + 8;
        const right = left + (view?.width ?? document.documentElement.clientWidth) - 16;
        const bottom = top + (view?.height ?? document.documentElement.clientHeight) - 16;
        const above = box.top - top - 6;
        const below = bottom - box.bottom - 6;
        const preferred = anchor.startsWith("top");
        if (!reference) panel.style.setProperty("--button-width", box.width + "px");
        const up = preferred
            ? above >= panel.scrollHeight || above > below
            : below < panel.scrollHeight && above > below;
        panel.style.setProperty(
            reference ? "--suggestion-room" : "--popup-room",
            Math.max(0, up ? above : below) + "px"
        );
        const start = anchor.endsWith("end") ? box.right - panel.offsetWidth : box.left;
        panel.style.left =
            Math.max(left, Math.min(right - panel.offsetWidth, start)) + "px";
        panel.style.top =
            Math.max(top, up ? box.top - panel.offsetHeight - 6 : box.bottom + 6) + "px";
        if (reference) {
            panel.style.position = "fixed";
            panel.style.visibility =
                box.bottom >= top && box.top <= bottom && Math.max(above, below) > 0
                    ? "visible"
                    : "hidden";
        }
        panel.dataset.side = up ? "top" : "bottom";
    }
    function schedule() {
        if (!frame) frame = requestAnimationFrame(place);
    }
    // A reference can grow from a loading label into an agenda. Refit the new
    // content before paint without changing sizes inside a resize callback.
    const content = reference ? new MutationObserver(place) : null;
    content?.observe(panel, { childList: true, subtree: true, characterData: true });
    const resize = new ResizeObserver(schedule);
    resize.observe(button);
    resize.observe(panel);
    if (reference) document.addEventListener("selectionchange", schedule);
    document.addEventListener("scroll", schedule, true);
    window.addEventListener("resize", schedule);
    view?.addEventListener("resize", schedule);
    view?.addEventListener("scroll", schedule);
    place();
    return () => {
        content?.disconnect();
        resize.disconnect();
        if (reference) panel.style.visibility = "hidden";
        document.removeEventListener("selectionchange", schedule);
        document.removeEventListener("scroll", schedule, true);
        window.removeEventListener("resize", schedule);
        view?.removeEventListener("resize", schedule);
        view?.removeEventListener("scroll", schedule);
        cancelAnimationFrame(frame);
    };
}
