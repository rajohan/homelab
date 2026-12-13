import { miraBrowserKeys, miraBrowserModifiers } from "@homelab/contracts/miraBrowser";
import type { DesktopBrowserPageInput } from "@homelab/contracts/miraDesktopBrowserView";

const wireKeys: Record<string, string> = {
    Backspace: "BackSpace",
    Enter: "Return",
    " ": "space",
    ArrowLeft: "Left",
    ArrowRight: "Right",
    ArrowDown: "Down",
    ArrowUp: "Up",
    PageDown: "Page_Down",
    PageUp: "Page_Up",
};
const editKeys = new Map<string, "BackSpace" | "Delete" | "Return">([
    ["deleteContentBackward", "BackSpace"],
    ["deleteContentForward", "Delete"],
    ["insertLineBreak", "Return"],
    ["insertParagraph", "Return"],
]);
const mouseButtons = ["left", "middle", "right"] as const;
const delta = (value: number) => Math.max(-2400, Math.min(2400, Math.round(value)));
const modifiersFor = (event: MouseEvent | KeyboardEvent) =>
    miraBrowserModifiers.filter(
        (modifier) =>
            ({
                ctrl: event.ctrlKey,
                alt: event.altKey,
                shift: event.shiftKey,
                super: event.metaKey,
            })[modifier]
    );

const pixel = (position: number, size: number, extent: number) =>
    size > 0
        ? Math.max(0, Math.min(extent - 1, Math.floor((position * extent) / size)))
        : 0;

/** Convert viewport coordinates to a pixel on the streamed page.
 * @param canvas - Displayed remote image, possibly scaled or zoomed.
 * @param x - Horizontal pointer position in the viewport.
 * @param y - Vertical pointer position in the viewport.
 * @returns The image pixel, clamped when pointer capture takes the cursor outside.
 */
export function desktopPagePoint(canvas: HTMLCanvasElement, x: number, y: number) {
    const rect = canvas.getBoundingClientRect();
    return {
        x: pixel(x - rect.left, rect.width, canvas.width),
        y: pixel(y - rect.top, rect.height, canvas.height),
    };
}

/** Route gestures to one displayed page. Changing documents detaches this entire input surface.
 * @param canvas - Canvas containing only the WebView page pixels.
 * @param keyboard - Local input for composed text and the on-screen keyboard.
 * @param send - Serialized page-scoped operation, already bound to the displayed document.
 * @param signal - Lifetime of the current document and human controller.
 * @returns Cursor feedback for the most recent mouse position on this document.
 */
export function attachDesktopBrowserInput(
    canvas: HTMLCanvasElement,
    keyboard: HTMLTextAreaElement,
    send: (input: DesktopBrowserPageInput) => void,
    signal: AbortSignal
) {
    const coordinates = (event: MouseEvent) =>
        desktopPagePoint(canvas, event.clientX, event.clientY);
    const on = { signal };
    type Point = { x: number; y: number };
    let down:
        | (Point & {
              id: number;
              gestureId: string;
              button: (typeof mouseButtons)[number];
              clickCount: 1 | 2 | 3;
              touch: boolean;
              last: Point;
          })
        | undefined;
    let touchPosition: { x: number; y: number } | undefined;
    const scrollTouch = (event: PointerEvent) => {
        if (event.pointerType !== "touch" || !down || event.pointerId !== down.id)
            return false;
        const point = coordinates(event);
        const from = touchPosition ?? down;
        if (!touchPosition && Math.hypot(point.x - down.x, point.y - down.y) <= 4)
            return false;
        touchPosition = point;
        if (point.x !== from.x || point.y !== from.y)
            send({
                action: "scroll",
                x: down.x,
                y: down.y,
                deltaX: delta(from.x - point.x),
                deltaY: delta(from.y - point.y),
            });
        return true;
    };
    let previousClick:
        | (Point & {
              at: number;
              button: (typeof mouseButtons)[number];
              count: 1 | 2 | 3;
          })
        | undefined;
    let hoverPoint: Point | undefined;
    let lastMove = -Infinity;
    let moveTimer: ReturnType<typeof setTimeout> | undefined;
    const resetHover = () => {
        clearTimeout(moveTimer);
        moveTimer = undefined;
        hoverPoint = undefined;
        canvas.style.removeProperty("cursor");
    };
    const sendHover = () => {
        moveTimer = undefined;
        if (!hoverPoint) return;
        lastMove = performance.now();
        send({ action: "move", ...hoverPoint });
    };
    canvas.addEventListener("pointerleave", resetHover, on);
    signal.addEventListener("abort", resetHover, { once: true });
    const cancel = () => {
        if (down && !down.touch)
            send({ action: "pointer_cancel", gestureId: down.gestureId, ...down.last });
        down = undefined;
        touchPosition = undefined;
        previousClick = undefined;
    };
    canvas.addEventListener(
        "pointerdown",
        (event) => {
            const button = mouseButtons[event.button];
            if (!event.isPrimary || !button || button === "right" || down) return;
            clearTimeout(moveTimer);
            moveTimer = undefined;
            hoverPoint = undefined;
            event.preventDefault();
            (event.pointerType === "touch" ? canvas : keyboard).focus({
                preventScroll: true,
            });
            canvas.setPointerCapture(event.pointerId);
            touchPosition = undefined;
            const point = coordinates(event);
            const clickCount =
                previousClick &&
                previousClick.button === button &&
                performance.now() - previousClick.at < 450 &&
                Math.hypot(point.x - previousClick.x, point.y - previousClick.y) <= 4
                    ? ({ 1: 2, 2: 3, 3: 1 } as const)[previousClick.count]
                    : 1;
            down = {
                ...point,
                id: event.pointerId,
                gestureId: crypto.randomUUID(),
                last: point,
                button,
                clickCount,
                touch: event.pointerType === "touch",
            };
            if (!down.touch)
                send({
                    action: "pointer_down",
                    ...point,
                    button,
                    clickCount,
                    gestureId: down.gestureId,
                    modifiers: modifiersFor(event),
                });
        },
        on
    );
    canvas.addEventListener(
        "pointermove",
        (event) => {
            if (down) {
                if (event.pointerId !== down.id) return;
                if (down.touch) {
                    scrollTouch(event);
                    return;
                }
                down.last = coordinates(event);
                send({
                    action: "pointer_move",
                    ...down.last,
                    gestureId: down.gestureId,
                    modifiers: modifiersFor(event),
                });
            } else if (event.pointerType === "mouse") {
                hoverPoint = coordinates(event);
                if (moveTimer === undefined) {
                    const remaining = 40 - (performance.now() - lastMove);
                    if (remaining <= 0) sendHover();
                    else moveTimer = setTimeout(sendHover, remaining);
                }
            }
        },
        on
    );
    const interrupted = (event: PointerEvent) => {
        if (down?.id === event.pointerId) cancel();
    };
    canvas.addEventListener("pointercancel", interrupted, on);
    canvas.addEventListener("lostpointercapture", interrupted, on);
    window.addEventListener("blur", cancel, on);
    canvas.addEventListener(
        "pointerup",
        (event) => {
            const start = down;
            if (!start || start.id !== event.pointerId) return;
            const scrolled = scrollTouch(event);
            down = undefined;
            const end = coordinates(event);
            const clicked =
                !scrolled && Math.hypot(end.x - start.x, end.y - start.y) <= 4;
            previousClick = clicked
                ? {
                      ...end,
                      at: performance.now(),
                      button: start.button,
                      count: start.clickCount,
                  }
                : undefined;
            if (start.touch) {
                if (clicked)
                    send({
                        action: "click_at",
                        ...end,
                        button: start.button,
                        count: start.clickCount === 2 ? 2 : 1,
                    });
                return;
            }
            const gesture = {
                ...end,
                gestureId: start.gestureId,
                modifiers: modifiersFor(event),
            };
            if (end.x !== start.last.x || end.y !== start.last.y)
                send({ action: "pointer_move", ...gesture });
            send({
                action: "pointer_up",
                ...gesture,
                button: start.button,
                clickCount: start.clickCount,
            });
        },
        on
    );
    canvas.addEventListener(
        "wheel",
        (event) => {
            if (event.ctrlKey || event.metaKey) return;
            event.preventDefault();
            const unit = [1, 16, canvas.height][event.deltaMode] ?? 1;
            send({
                action: "scroll",
                ...coordinates(event),
                deltaX: delta(event.deltaX * unit),
                deltaY: delta(event.deltaY * unit),
            });
        },
        { signal, passive: false }
    );

    const keyDown = (event: KeyboardEvent) => {
        if (event.defaultPrevented || event.isComposing || event.key === "Process")
            return;
        const modified = event.ctrlKey || event.altKey || event.metaKey;
        if (event.key.length === 1 && (!modified || event.getModifierState("AltGraph"))) {
            if (event.target === canvas) {
                event.preventDefault();
                send({ action: "type_text", text: event.key });
            }
            return;
        }
        const wireKey =
            wireKeys[event.key] ??
            (event.key.length === 1 ? event.key.toLowerCase() : event.key);
        const key = miraBrowserKeys.find((value) => value === wireKey);
        if (!key) return;
        event.preventDefault();
        event.stopPropagation();
        send({ action: "key", key, modifiers: modifiersFor(event) });
    };
    canvas.addEventListener("keydown", keyDown, on);
    keyboard.addEventListener("keydown", keyDown, on);
    keyboard.addEventListener(
        "beforeinput",
        (event) => {
            if (event.isComposing) return;
            const key = editKeys.get(event.inputType);
            if (!key || !event.cancelable) return;
            event.preventDefault();
            send({ action: "key", key, modifiers: [] });
        },
        on
    );
    const commit = () => {
        const text = keyboard.value;
        keyboard.value = "";
        if (text) send({ action: "type_text", text });
    };
    keyboard.addEventListener(
        "input",
        (event) => {
            if (!(event instanceof InputEvent) || !event.isComposing) commit();
        },
        on
    );
    // Some IMEs emit their final input before compositionend, others afterwards.
    keyboard.addEventListener(
        "compositionend",
        () =>
            queueMicrotask(() => {
                if (!signal.aborted) commit();
            }),
        on
    );
    return (point: Point, cursor: string) => {
        if (!signal.aborted && hoverPoint?.x === point.x && hoverPoint.y === point.y)
            canvas.style.cursor = cursor;
    };
}
