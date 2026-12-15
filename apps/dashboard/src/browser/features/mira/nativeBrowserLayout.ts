import { checkDesktopRequestMenuEdges } from "@homelab/contracts/generated/httpValidators";

import type { NativeBrowserBounds } from "./desktopClient";

const cutouts =
    '[role="menu"],[role="listbox"],[data-browser-cutout],[data-ui="popup"]:popover-open';
const overlays =
    '[aria-modal="true"],dialog[open],[role="tooltip"],[data-browser-overlay],' + cutouts;

// The native child applies the same rounded clipping as the dashboard. Hit testing
// through the cutout can legitimately find an ancestor behind the workspace.
function inRoundedCutout(slot: HTMLElement, x: number, y: number) {
    for (let parent = slot.parentElement; parent; parent = parent.parentElement) {
        const style = getComputedStyle(parent);
        if (style.overflowX === "visible" || style.overflowY === "visible") continue;
        const box = parent.getBoundingClientRect();
        const dx = Math.min(x - box.left, box.right - x);
        const dy = Math.min(y - box.top, box.bottom - y);
        if (dx < 0 || dy < 0) continue;
        const side = x < box.left + box.width / 2 ? "left" : "right";
        const edge = y < box.top + box.height / 2 ? "top" : "bottom";
        const radius = style.getPropertyValue(`border-${edge}-${side}-radius`);
        if (!/^\d+(?:\.\d+)?px$/u.test(radius)) continue;
        const r = Number(radius.slice(0, -2));
        if (dx < r && dy < r && Math.hypot(r - dx, r - dy) > r) return true;
    }
    return false;
}

/** Measure the visible page slot. The native child must yield to dashboard menus and dialogs.
 * @returns The allowed rectangle in CSS pixels, or zero area for an obscured slot.
 */
export function nativeBrowserBounds(
    element: HTMLElement,
    zoom: number
): NativeBrowserBounds {
    const hidden = { x: 0, y: 0, width: 0, height: 0, zoom };
    if (document.hidden || !element.isConnected) return hidden;
    const r = element.getBoundingClientRect();
    const x = Math.max(0, Math.ceil(r.left));
    const y = Math.max(0, Math.ceil(r.top));
    const right = Math.min(innerWidth, Math.floor(r.right));
    const bottom = Math.min(innerHeight, Math.floor(r.bottom));
    if (right <= x || bottom <= y) return hidden;
    const clipped: Element[] = [];
    const menuEdges: number[] = [];
    for (const item of document.querySelectorAll(overlays)) {
        const box = item.getBoundingClientRect();
        if (!box.width || !box.height) continue;
        if (item.matches("[aria-modal=true],dialog[open]")) return hidden;
        if (box.right <= x || box.left >= right || box.bottom <= y || box.top >= bottom)
            continue;
        if (!item.matches(cutouts) || clipped.length >= 8) return hidden;
        clipped.push(item);
        menuEdges.push(
            Math.max(x, Math.floor(box.left)),
            Math.max(y, Math.floor(box.top)),
            Math.min(right, Math.ceil(box.right)),
            Math.min(bottom, Math.ceil(box.bottom))
        );
    }
    // An overflow ancestor or sticky dashboard header can also cover the slot.
    for (const px of [x + 1, (x + right) / 2, right - 1])
        for (const py of [y + 1, (y + bottom) / 2, bottom - 1]) {
            const hit = document.elementFromPoint(px, py);
            if (element.contains(hit) || clipped.some((item) => item.contains(hit)))
                continue;
            if (!hit?.contains(element) || !inRoundedCutout(element, px, py))
                return hidden;
        }
    const bounds = { x, y, width: right - x, height: bottom - y, zoom };
    if (menuEdges.length === 0) return bounds;
    return checkDesktopRequestMenuEdges(menuEdges) ? { ...bounds, menuEdges } : hidden;
}

/** Coalesce layout changes into at most one bridge write per frame.
 * @returns Cleanup for all attached layout listeners.
 */
export function observeNativeBrowserLayout(element: HTMLElement, update: () => void) {
    let frame = 0;
    const schedule = () => {
        if (!frame)
            frame = requestAnimationFrame(() => {
                frame = 0;
                update();
            });
    };
    const resize = new ResizeObserver(schedule);
    const portals = new MutationObserver((changes) => {
        if (
            changes.some(
                (change) =>
                    change.attributeName !== "style" ||
                    (change.target instanceof Element && change.target.matches(overlays))
            )
        )
            schedule();
    });
    resize.observe(element);
    portals.observe(document.body, {
        childList: true,
        subtree: true,
        attributes: true,
        attributeFilter: ["aria-expanded", "aria-modal", "open", "hidden", "style"],
    });
    window.addEventListener("scroll", schedule, true);
    window.addEventListener("resize", schedule);
    document.addEventListener("visibilitychange", update);
    return () => {
        cancelAnimationFrame(frame);
        resize.disconnect();
        portals.disconnect();
        window.removeEventListener("scroll", schedule, true);
        window.removeEventListener("resize", schedule);
        document.removeEventListener("visibilitychange", update);
    };
}
