// Executed only in the first-party dashboard to bound the native child to its visible slot.
(() => {
    const slot = document.querySelector("[data-mira-native-browser-surface]");
    if (!slot || document.hidden) return null;
    const dialogs = document.querySelectorAll("[aria-modal=true],dialog[open]");
    if (
        [...dialogs].some(
            (d) =>
                d.checkVisibility() &&
                d.getBoundingClientRect().width &&
                d.getBoundingClientRect().height
        )
    )
        return null;
    const rect = slot.getBoundingClientRect();
    const x = Math.ceil(Math.max(0, rect.left));
    const y = Math.ceil(Math.max(0, rect.top));
    const right = Math.floor(Math.min(innerWidth, rect.right));
    const bottom = Math.floor(Math.min(innerHeight, rect.bottom));
    const radius = [0, 0, 0, 0];
    /** Read a computed CSS length in pixels.
     * @param {string} value - A computed style value.
     * @returns The pixel value for this edge.
     */
    function px(value) {
        return Number(value.replace(/px$/, "")) || 0;
    }
    for (let el = slot; el; el = el.parentElement) {
        const s = getComputedStyle(el);
        if (s.overflowX === "visible" && s.overflowY === "visible") continue;
        const r = el.getBoundingClientRect();
        const l = Math.abs(x - r.left - px(s.borderLeftWidth)) <= 1;
        const t = Math.abs(y - r.top - px(s.borderTopWidth)) <= 1;
        const b = Math.abs(bottom - r.bottom + px(s.borderBottomWidth)) <= 1;
        const e = Math.abs(right - r.right + px(s.borderRightWidth)) <= 1;
        const corners = [
            l && t && px(s.borderTopLeftRadius),
            e && t && px(s.borderTopRightRadius),
            e && b && px(s.borderBottomRightRadius),
            l && b && px(s.borderBottomLeftRadius),
        ];
        for (const [index, corner] of corners.entries()) {
            if (corner) radius[index] = Math.max(radius[index], Math.ceil(corner));
        }
    }
    return [x, y, right, bottom, ...radius];
})();
