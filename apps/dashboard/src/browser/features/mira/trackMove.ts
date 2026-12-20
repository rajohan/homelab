const stop = (event: MouseEvent) => {
    if (event.detail) {
        event.preventDefault();
        event.stopImmediatePropagation();
    }
};

/** Keep pointer tracking outside React. Update the component tree only when the target changes.
 * @param press - Button coordinates or keyboard activation from the source control.
 * @param targets - Only mounted, enabled drop targets in this region.
 * @param show - Display the source at drag activation and highlight the current destination.
 * @param finish - Commit one target or discard the operation.
 * @returns Cancellation for unmount or interruption.
 */
export function trackMove<T>(
    press: { readonly currentTarget: HTMLElement; preventDefault: () => void } & (
        | Pick<PointerEvent, "pointerId" | "pointerType" | "clientX" | "clientY">
        | Pick<KeyboardEvent, "key">
    ),
    targets: ReadonlyMap<HTMLElement, T>,
    show: (over?: HTMLElement) => void,
    finish: (value?: T) => void
) {
    const source = press.currentTarget;
    const doc = source.ownerDocument;
    const keyboard = "key" in press;
    const pointer = keyboard ? undefined : press.pointerId;
    const touch = !keyboard && press.pointerType === "touch";
    const rect = source.getBoundingClientRect();
    const startX = keyboard ? rect.left : press.clientX,
        startY = keyboard ? rect.top : press.clientY;
    let x = startX,
        y = startY,
        moving = false,
        frame = 0;
    let over: HTMLElement | undefined;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const controller = new AbortController();
    const options = { capture: true, signal: controller.signal };
    let ghost: HTMLElement | undefined;
    function end(commit = false) {
        if (controller.signal.aborted) return;
        controller.abort();
        clearTimeout(timer);
        cancelAnimationFrame(frame);
        ghost?.remove();
        if (moving) {
            if (!keyboard) {
                doc.addEventListener("click", stop, { once: true, capture: true });
                setTimeout(() => doc.removeEventListener("click", stop, true), 0);
            }
            finish(
                commit && source.isConnected && over?.isConnected
                    ? targets.get(over)
                    : undefined
            );
        }
    }
    const cancel = () => end();
    function highlight(next?: HTMLElement) {
        if (over === next) return;
        over = next;
        show(over);
    }
    function position() {
        if (!ghost || !source.isConnected) {
            cancel();
            return;
        }
        ghost.style.translate =
            rect.left + x - startX + "px " + (rect.top + y - startY) + "px";
        let node = doc.elementFromPoint(x, y);
        let target: HTMLElement | undefined;
        let scrolled = false;
        while (node) {
            if (node instanceof HTMLElement) {
                if (!target && targets.has(node)) target = node;
                if (
                    !scrolled &&
                    node.scrollHeight > node.clientHeight &&
                    (node === doc.scrollingElement ||
                        /auto|scroll/.test(getComputedStyle(node).overflowY))
                ) {
                    const box =
                        node === doc.scrollingElement
                            ? { top: 0, bottom: innerHeight }
                            : node.getBoundingClientRect();
                    const before = node.scrollTop;
                    if (y < box.top + 32) node.scrollTop -= 10;
                    else if (y > box.bottom - 32) node.scrollTop += 10;
                    scrolled = node.scrollTop !== before;
                }
            }
            node = node.parentElement;
        }
        highlight(target);
        if (scrolled) frame = requestAnimationFrame(position);
    }
    function begin() {
        moving = true;
        over = [...targets.keys()].find((node) => node.contains(source));
        show(over);
        if (keyboard) return;
        ghost = source.cloneNode(true) as HTMLElement;
        ghost.inert = true;
        ghost.dataset.dragPreview = "";
        ghost.style.transformOrigin =
            startX - rect.left + "px " + (startY - rect.top) + "px";
        ghost.setAttribute("aria-hidden", "true");
        ghost.removeAttribute("id");
        for (const el of ghost.querySelectorAll("[id]")) el.removeAttribute("id");
        Object.assign(ghost.style, {
            position: "fixed",
            left: "var(--viewport-left, 0px)",
            top: "0",
            width: rect.width + "px",
            zIndex: "100",
            pointerEvents: "none",
            opacity: "0.94",
            boxShadow: "0 12px 32px #0008",
            background: "var(--homelab-raised)",
            transition: "none",
        });
        (source.closest("dialog") ?? doc.body).append(ghost);
        position();
    }
    // Capturing blur also sees focus leave the previous card or input on
    // pointerdown. Only leaving the window should cancel the new gesture.
    window.addEventListener("blur", cancel, { signal: controller.signal });
    doc.addEventListener("pointerdown", cancel, options);
    doc.addEventListener("visibilitychange", cancel, options);
    doc.addEventListener(
        "keydown",
        (event) => {
            if (event.key === "Escape" || event.key === "Tab") {
                if (moving && event.key === "Escape") {
                    event.preventDefault();
                    event.stopPropagation();
                }
                cancel();
                return;
            }
            if (!keyboard) return;
            if (event.key === " " || event.key === "Enter") {
                event.preventDefault();
                if (!event.repeat) end(true);
                return;
            }
            const lanes = [...targets.keys()].toSorted((a, b) =>
                a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING ? -1 : 1
            );
            const index = over ? lanes.indexOf(over) : 0;
            const offset: Record<string, number> = {
                ArrowRight: 1,
                ArrowDown: 1,
                ArrowLeft: -1,
                ArrowUp: -1,
            };
            const step = offset[event.key];
            if (step === undefined) return;
            event.preventDefault();
            const next = lanes[index + step];
            if (next) {
                highlight(next);
                next.scrollIntoView({ block: "nearest" });
            }
        },
        options
    );
    if (keyboard) {
        press.preventDefault();
        begin();
        return cancel;
    }
    if (touch) timer = setTimeout(begin, 250);
    doc.addEventListener(
        "pointermove",
        (event) => {
            if (event.pointerId !== pointer) return;
            x = event.clientX;
            y = event.clientY;
            if (!moving) {
                if (Math.hypot(x - startX, y - startY) < 5) return;
                if (touch) {
                    cancel();
                    return;
                }
                begin();
            }
            cancelAnimationFrame(frame);
            frame = requestAnimationFrame(position);
        },
        options
    );
    doc.addEventListener(
        "touchmove",
        (event) => {
            if (moving && event.cancelable) event.preventDefault();
        },
        { ...options, passive: false }
    );
    doc.addEventListener(
        "contextmenu",
        (event) => {
            if (moving) event.preventDefault();
        },
        options
    );
    doc.addEventListener("pointercancel", cancel, options);
    doc.addEventListener(
        "pointerup",
        (event) => {
            if (event.pointerId !== pointer) return;
            if (moving) {
                x = event.clientX;
                y = event.clientY;
                position();
            }
            end(true);
        },
        options
    );
    return cancel;
}
