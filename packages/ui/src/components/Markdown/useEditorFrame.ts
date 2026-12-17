import { type RefObject, useLayoutEffect } from "react";

/** Fit the whole editor into the visible scrollport when its layout changes on touch devices.
 * @param ref - The frame containing the toolbar and the scrollable writing area.
 */
export function useEditorFrame(ref: RefObject<HTMLDivElement | null>): void {
    useLayoutEffect(() => {
        const field = ref.current;
        const viewport = window.visualViewport;
        if (!field || !viewport || !matchMedia("(pointer: coarse)").matches) return;
        const frame = field.closest<HTMLElement>("[data-editor-frame]") ?? field;
        const editor = field.querySelector<HTMLElement>(".markdown-input");
        if (!editor) return;
        const ancestors: HTMLElement[] = [];
        for (
            let node = frame.parentElement;
            node && node !== document.body;
            node = node.parentElement
        ) {
            if (getComputedStyle(node).overflowY !== "visible") ancestors.push(node);
        }
        const scroller =
            ancestors.find((parent) =>
                /^(auto|scroll|overlay)$/.test(getComputedStyle(parent).overflowY)
            ) ?? globalThis;

        let pending = 0;
        const fit = () => {
            pending = 0;
            if (viewport.scale !== 1 || document.activeElement !== editor) return;
            let first = viewport.offsetTop;
            let last = first + viewport.height;
            for (const parent of ancestors) {
                const start = parent.getBoundingClientRect().top + parent.clientTop;
                first = Math.max(first, start);
                last = Math.min(last, start + parent.clientHeight);
            }
            const header =
                Number(getComputedStyle(field).scrollMarginTop.replace("px", "")) || 0;
            const top = first + header + 8;
            const bottom = last - 8;
            const chrome =
                frame.scrollHeight +
                frame.offsetHeight -
                frame.clientHeight -
                editor.offsetHeight;
            const room = Math.floor(bottom - top - chrome);
            if (room <= 0) return;
            field.style.setProperty("--editor-room", `${room}px`);
            const rect = frame.getBoundingClientRect();
            const delta =
                rect.top < top ? rect.top - top : Math.max(0, rect.bottom - bottom);
            if (Math.abs(delta) >= 1)
                scroller.scrollBy({ top: delta, behavior: "instant" });
            // A keyboard resize can clip the last line without causing a Lexical selection update.
            const selection = document.getSelection();
            if (
                !selection?.isCollapsed ||
                !selection.rangeCount ||
                !editor.contains(selection.anchorNode)
            )
                return;
            const range = selection.getRangeAt(0);
            const caret = range.getBoundingClientRect();
            const node = range.startContainer;
            const line = caret.height
                ? caret
                : (node instanceof Element
                      ? node
                      : node.parentElement
                  )?.getBoundingClientRect();
            if (line?.height) {
                const area = editor.getBoundingClientRect();
                editor.scrollTop +=
                    Math.min(0, line.top - area.top) +
                    Math.max(0, line.bottom - area.bottom);
            }
        };
        const schedule = () => {
            if (!pending && document.activeElement === editor)
                pending = requestAnimationFrame(() => {
                    fit();
                });
        };
        const resize = new ResizeObserver(schedule);
        resize.observe(frame);
        resize.observe(scroller instanceof HTMLElement ? scroller : document.body);
        editor.addEventListener("focus", schedule);
        const release = () => field.style.removeProperty("--editor-room");
        editor.addEventListener("blur", release);
        viewport.addEventListener("resize", schedule);
        viewport.addEventListener("scroll", schedule);
        schedule();
        return () => {
            cancelAnimationFrame(pending);
            resize.disconnect();
            editor.removeEventListener("focus", schedule);
            editor.removeEventListener("blur", release);
            viewport.removeEventListener("resize", schedule);
            viewport.removeEventListener("scroll", schedule);
        };
    }, [ref]);
}
