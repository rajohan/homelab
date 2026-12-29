export type Placement = "bottom end" | "bottom start" | "top start" | "auto start";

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
    const bounds = button.closest("[data-popup-bounds]") ?? document.documentElement;
    const view = window.visualViewport;
    let frame = 0;
    function place() {
        cancelAnimationFrame(frame);
        frame = 0;
        const box = (reference?.() ?? button).getBoundingClientRect();
        const page = bounds.getBoundingClientRect();
        const top = (view?.offsetTop ?? 0) + 8;
        const left = Math.max(page.left, view?.offsetLeft ?? 0) + 8;
        const right =
            Math.min(page.right, view ? view.offsetLeft + view.width : page.right) - 8;
        const bottom = top + (view?.height ?? document.documentElement.clientHeight) - 16;
        panel.style.setProperty("--popup-width", Math.max(0, right - left) + "px");
        panel.style.setProperty("--popup-center", (left + right) / 2 + "px");
        const above = box.top - top - 6;
        const below = bottom - box.bottom - 6;
        if (!reference) panel.style.setProperty("--button-width", box.width + "px");
        let up = above > below;
        if (anchor === "top start" && above >= panel.scrollHeight) up = true;
        if (anchor.startsWith("bottom") && below >= panel.scrollHeight) up = false;
        panel.style.setProperty(
            reference ? "--suggestion-room" : "--popup-room",
            Math.max(0, Math.min(bottom - top, up ? above : below)) + "px"
        );
        panel.dataset.side = up ? "top" : "bottom";
        const start = anchor.endsWith("end") ? box.right - panel.offsetWidth : box.left;
        const x = Math.max(left, Math.min(right - panel.offsetWidth, start));
        panel.style.left = x + "px";
        // The on-screen keyboard can reduce the visual viewport before the
        // trigger moves. Keep the panel in reach during that transition.
        const y = up ? box.top - panel.offsetHeight - 6 : box.bottom + 6;
        panel.style.top = Math.max(top, Math.min(bottom - panel.offsetHeight, y)) + "px";
        if (reference) {
            panel.style.position = "fixed";
            panel.style.visibility =
                box.bottom >= top && box.top <= bottom && Math.max(above, below) > 0
                    ? "visible"
                    : "hidden";
        }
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
