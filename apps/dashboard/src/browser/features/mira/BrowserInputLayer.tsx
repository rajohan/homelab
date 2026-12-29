import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
import { Button, IconButton } from "@homelab/ui";
import { Keyboard, Unplug } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { BrowserClipboard, type BrowserClipboardControls } from "./BrowserClipboard";
import { browserDownloadRecipient } from "./browserDownloadRecipient";
import { BrowserPageActions, type PageNavigation } from "./BrowserPageActions";
import { BrowserPageDialog } from "./BrowserPageDialog";
import { BrowserSelectMenu } from "./BrowserSelectMenu";
import {
    type BrowserStream,
    type BrowserStreamStatus,
    openBrowserStream,
} from "./browserStream";

/** Chromium's modifier bits for an input event.
 * @param event - The local event whose held modifier keys are read.
 * @returns Alt, Ctrl, Meta and Shift as the browser's bit mask.
 */
function modifiers(event: {
    readonly altKey: boolean;
    readonly ctrlKey: boolean;
    readonly metaKey: boolean;
    readonly shiftKey: boolean;
}) {
    return (
        (event.altKey ? 1 : 0) |
        (event.ctrlKey ? 2 : 0) |
        (event.metaKey ? 4 : 0) |
        (event.shiftKey ? 8 : 0)
    );
}

/** Send the operator's keyboard, touch and pointer input for the current control period.
 * @returns An input surface over the picture, with the page's lists and dialogs.
 */
export function BrowserInputLayer({
    accessId,
    epoch,
    overlay,
    status,
    tabs,
    navigate,
    clipboard,
    onControlsChange,
}: {
    readonly overlay: HTMLDivElement | null;
    readonly status: BrowserStreamStatus | null;
    readonly tabs: MiraBrowserTabs | null;
    readonly navigate: PageNavigation;
    readonly clipboard: BrowserClipboardControls | null;
    readonly onControlsChange: (controls: BrowserClipboardControls | null) => void;
    readonly accessId: string;
    readonly epoch: string;
}) {
    const target = useRef<HTMLCanvasElement>(null);
    const keyboard = useRef<HTMLTextAreaElement>(null);
    const stream = useRef<BrowserStream | null>(null);
    const [attempt, setAttempt] = useState(0);
    const claim = useRef(false);
    const retryDelay = useRef(1000);
    // The secondary click whose page actions the browser was asked for.
    const [asked, setAsked] = useState<{
        id: number;
        x: number;
        y: number;
        restoreFocus: () => void;
    } | null>(null);
    const [state, setState] = useState<
        "connecting" | "claiming" | "connected" | "disconnected"
    >("connecting");
    useEffect(() => {
        const element = target.current;
        const field = keyboard.current;
        if (!element || !field) return;
        let retry: ReturnType<typeof setTimeout> | undefined;
        let waiting = false;
        let active = true;
        const reconnect = () => {
            if (waiting && !document.hidden) {
                waiting = false;
                clearTimeout(retry);
                setAttempt((value) => value + 1);
            }
        };
        // Only the operator's click may displace another view. Automatic
        // reconnects and background windows can only claim a free input stream.
        const input = openBrowserStream(
            {
                id: accessId,
                epoch,
                input: claim.current ? "claim" : "1",
                recipient: browserDownloadRecipient(),
            },
            {
                hello: () => {
                    if (!active) return;
                    retryDelay.current = 1000;
                    stream.current = input;
                    setState("connected");
                },
                closed: () => {
                    if (!active) return;
                    stream.current = null;
                    cancelTouch();
                    setState("disconnected");
                    waiting = true;
                    if (!document.hidden) {
                        retry = setTimeout(reconnect, retryDelay.current);
                        retryDelay.current = Math.min(retryDelay.current * 2, 15_000);
                    }
                },
            }
        );
        claim.current = false;
        const place = (event: MouseEvent) => {
            const box = element.getBoundingClientRect();
            return {
                x: Math.min(Math.max((event.clientX - box.left) / box.width, 0), 1),
                y: Math.min(Math.max((event.clientY - box.top) / box.height, 0), 1),
            };
        };
        let moved: PointerEvent | null = null;
        let frame = 0;
        const flush = () => {
            frame = 0;
            if (!moved) return;
            input.input({
                type: "pointer",
                phase: "move",
                ...place(moved),
                button: 0,
                buttons: moved.buttons,
                count: 0,
                modifiers: modifiers(moved),
            });
            moved = null;
        };
        // A finger scrolls the page when it moves and taps it when it does not.
        let touch: {
            id: number;
            at: { x: number; y: number };
            x: number;
            y: number;
            scrolling: boolean;
        } | null = null;
        let hold: ReturnType<typeof setTimeout> | undefined;
        let suppressMenuUntil = 0;
        const cancelTouch = () => {
            clearTimeout(hold);
            touch = null;
        };
        const swipe = (event: PointerEvent) => {
            if (touch?.id !== event.pointerId) return false;
            const far = Math.hypot(event.clientX - touch.x, event.clientY - touch.y) > 12;
            if (!touch.scrolling && !far) return true;
            clearTimeout(hold);
            if (touch.x !== event.clientX || touch.y !== event.clientY)
                input.input({
                    type: "wheel",
                    ...touch.at,
                    deltaX: touch.x - event.clientX,
                    deltaY: touch.y - event.clientY,
                    modifiers: 0,
                });
            touch = { ...touch, x: event.clientX, y: event.clientY, scrolling: true };
            return true;
        };
        const move = (event: PointerEvent) => {
            if (event.pointerType === "touch") {
                swipe(event);
                return;
            }
            // One position a frame is all the page can show.
            moved = event;
            frame ||= requestAnimationFrame(flush);
        };
        // The pointer has no click count of its own: count presses that follow closely.
        let pressed = { at: 0, x: 0, y: 0, button: -1, count: 0 };
        const press = (event: PointerEvent) => {
            if (event.button < 0 || event.button > 4) return;
            event.preventDefault();
            if (event.pointerType === "touch") {
                cancelTouch();
                if (!event.isPrimary || event.button !== 0) return;
                // Blurring the keyboard can resize the picture under the finger.
                // Keep the original point and leave the keyboard open across fields.
                element.setPointerCapture(event.pointerId);
                touch = {
                    id: event.pointerId,
                    at: place(event),
                    x: event.clientX,
                    y: event.clientY,
                    scrolling: false,
                };
                hold = setTimeout(() => {
                    if (!touch || touch.scrolling) return;
                    const { at } = touch;
                    cancelTouch();
                    suppressMenuUntil = performance.now() + 1500;
                    openMenu(event.clientX, event.clientY, at);
                }, 500);
                return;
            }
            (event.pointerType === "mouse" ? field : element).focus({
                preventScroll: true,
            });
            if (event.button === 2) return;
            element.setPointerCapture(event.pointerId);
            flush();
            const repeated =
                pressed.button === event.button &&
                event.timeStamp - pressed.at < 500 &&
                Math.abs(event.clientX - pressed.x) < 5 &&
                Math.abs(event.clientY - pressed.y) < 5;
            pressed = {
                at: event.timeStamp,
                button: event.button,
                x: event.clientX,
                y: event.clientY,
                count: repeated ? (pressed.count % 3) + 1 : 1,
            };
            input.input({
                type: "pointer",
                phase: "down",
                ...place(event),
                button: event.button,
                buttons: event.buttons,
                count: pressed.count,
                modifiers: modifiers(event),
            });
        };
        const lift = (event: PointerEvent) => {
            if (touch?.id === event.pointerId) {
                // A short swipe can reach pointerup with no intermediate move.
                if (event.type === "pointerup") swipe(event);
                const tapped = !touch.scrolling && event.type === "pointerup";
                const { at } = touch;
                cancelTouch();
                if (!tapped) return;
                if (document.activeElement !== field)
                    element.focus({ preventScroll: true });
                // A finger that did not move is one press of the main button.
                for (const phase of ["down", "up"] as const)
                    input.input({
                        type: "pointer",
                        phase,
                        ...at,
                        button: 0,
                        buttons: phase === "down" ? 1 : 0,
                        count: 1,
                        modifiers: 0,
                    });
                return;
            }
            if (event.pointerType === "touch") return;
            if (event.button > 4 || event.button === 2) return;
            flush();
            input.input({
                type: "pointer",
                phase: "up",
                ...place(event),
                // A cancelled pointer names no button: it ends the main one.
                button: Math.max(event.button, 0),
                buttons: event.buttons,
                count: pressed.count,
                modifiers: modifiers(event),
            });
        };
        const wheel = (event: WheelEvent) => {
            event.preventDefault();
            // Lines and pages become the pixels a mouse wheel usually scrolls.
            const unit = [1, 40, 800][event.deltaMode] ?? 1;
            input.input({
                type: "wheel",
                ...place(event),
                deltaX: event.deltaX * unit,
                deltaY: event.deltaY * unit,
                modifiers: modifiers(event),
            });
        };
        // The keys that are down, so each is let go when the focus leaves with it held.
        const held = new Map<string, [string, number, number]>();
        const left = (event: FocusEvent) => {
            if (event.relatedTarget === element || event.relatedTarget === field) return;
            for (const [code, [name, keyCode, location]] of held)
                input.input({
                    type: "key",
                    down: false,
                    key: name,
                    code,
                    keyCode,
                    text: null,
                    modifiers: 0,
                    repeat: false,
                    location,
                });
            held.clear();
        };
        const key = (event: KeyboardEvent) => {
            // Text from an input method arrives whole when it is composed.
            // An on-screen keyboard names no key: its text arrives as input instead.
            if (
                event.isComposing ||
                event.key === "Process" ||
                event.key === "Dead" ||
                event.key === "Unidentified"
            )
                return;
            if (event.key === "Escape") event.stopPropagation();
            event.preventDefault();
            const down = event.type === "keydown";
            if (down) held.set(event.code, [event.key, event.keyCode, event.location]);
            else held.delete(event.code);
            // AltGr reports Ctrl and Alt on some keyboards, yet it types a character.
            const graph = event.getModifierState("AltGraph");
            const typed =
                (event.key.length === 1 ||
                    (event.key.length === 2 &&
                        (event.key.codePointAt(0) ?? 0) > 0xff_ff)) &&
                (graph || (!event.ctrlKey && !event.metaKey))
                    ? event.key
                    : null;
            input.input({
                type: "key",
                down,
                key: event.key,
                code: event.code,
                // The page still reads this number, and only this field has it.
                keyCode: event.keyCode,
                text: event.key === "Enter" ? "\r" : typed,
                // Sent as Ctrl and Alt, the character would be taken for a shortcut.
                modifiers: graph && typed ? modifiers(event) & 8 : modifiers(event),
                repeat: event.repeat,
                location: event.location,
            });
        };
        // Some browsers report the composed text once more as input. It is sent once.
        let committed = "";
        const composed = (event: CompositionEvent) => {
            if (!event.data) return;
            input.input({ type: "text", text: event.data });
            committed = event.data;
            setTimeout(() => {
                committed = "";
            }, 0);
        };
        const tap = (name: string, code: number, text: string | null) => {
            for (const down of [true, false])
                input.input({
                    type: "key",
                    down,
                    key: name,
                    code: name,
                    keyCode: code,
                    text: down ? text : null,
                    modifiers: 0,
                    repeat: false,
                    location: 0,
                });
        };
        // What an on-screen keyboard or a dictation writes into the hidden field.
        const written = (event: Event) => {
            if (!(event instanceof InputEvent) || event.isComposing) return;
            if (
                event.inputType.includes("Composition") ||
                (committed && event.data === committed)
            ) {
                committed = "";
                field.value = " ";
                return;
            }
            if (event.inputType === "deleteContentBackward") tap("Backspace", 8, null);
            else if (event.inputType === "insertLineBreak") tap("Enter", 13, "\r");
            else if (event.inputType.startsWith("insert") && event.data)
                input.input({ type: "text", text: event.data });
            // Kept non-empty, so the keyboard still reports a backspace.
            field.value = " ";
        };
        const menu = (event: MouseEvent) => {
            event.preventDefault();
            if (touch || ("pointerType" in event && event.pointerType === "touch"))
                return;
            if (performance.now() < suppressMenuUntil && (event.clientX || event.clientY))
                return;
            const box = element.getBoundingClientRect();
            const keyed = !event.clientX && !event.clientY;
            const x = keyed ? box.left + box.width / 2 : event.clientX;
            const y = keyed ? box.top + box.height / 2 : event.clientY;
            if (box.width && box.height)
                openMenu(x, y, keyed ? { x: 0.5, y: 0.5 } : place(event));
        };
        function openMenu(x: number, y: number, at: { x: number; y: number }) {
            const id = Math.floor(Math.random() * 2 ** 48) + 1;
            flush();
            input.input({
                type: "context",
                id,
                ...at,
            });
            setAsked({
                id,
                x,
                y,
                restoreFocus: () => element?.focus({ preventScroll: true }),
            });
        }
        const lost = (event: PointerEvent) => {
            if (event.pointerId === touch?.id) cancelTouch();
        };
        element.addEventListener("lostpointercapture", lost);
        document.addEventListener("visibilitychange", cancelTouch);
        element.addEventListener("pointermove", move);
        element.addEventListener("pointerdown", press);
        element.addEventListener("pointerup", lift);
        element.addEventListener("pointercancel", lift);
        element.addEventListener("wheel", wheel, { passive: false });
        element.addEventListener("keydown", key);
        element.addEventListener("keyup", key);
        element.addEventListener("contextmenu", menu);
        element.addEventListener("blur", left);
        field.addEventListener("blur", left);
        field.value = " ";
        field.addEventListener("keydown", key);
        field.addEventListener("keyup", key);
        field.addEventListener("compositionend", composed);
        field.addEventListener("input", written);
        document.addEventListener("visibilitychange", reconnect);
        return () => {
            active = false;
            cancelTouch();
            element.removeEventListener("lostpointercapture", lost);
            document.removeEventListener("visibilitychange", cancelTouch);
            clearTimeout(retry);
            cancelAnimationFrame(frame);
            stream.current = null;
            document.removeEventListener("visibilitychange", reconnect);
            element.removeEventListener("pointermove", move);
            element.removeEventListener("pointerdown", press);
            element.removeEventListener("pointerup", lift);
            element.removeEventListener("pointercancel", lift);
            element.removeEventListener("wheel", wheel);
            element.removeEventListener("keydown", key);
            element.removeEventListener("keyup", key);
            element.removeEventListener("contextmenu", menu);
            element.removeEventListener("blur", left);
            field.removeEventListener("blur", left);
            field.removeEventListener("keydown", key);
            field.removeEventListener("keyup", key);
            field.removeEventListener("compositionend", composed);
            field.removeEventListener("input", written);
            input.close();
        };
    }, [accessId, epoch, attempt]);
    const menu = state === "connected" ? status?.menu : null;
    const dialog = state === "connected" ? status?.dialog : null;
    const context =
        state === "connected" && asked && status?.context?.id === asked.id
            ? status.context
            : null;
    return (
        <>
            <div className="relative col-start-1 row-start-1 overflow-hidden">
                {/* Never drawn on: a canvas is the element that takes focus and raw input. */}
                <canvas
                    aria-label="Control remote Chromium"
                    ref={target}
                    tabIndex={0}
                    className="absolute inset-0 size-full touch-none select-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300"
                    style={{
                        WebkitTouchCallout: "none",
                        cursor: status?.cursor ?? "default",
                    }}
                />
                <textarea
                    ref={keyboard}
                    aria-label="Type in the browser page"
                    tabIndex={-1}
                    className="sr-only text-base"
                    autoCapitalize="none"
                    autoComplete="off"
                    autoCorrect="off"
                    spellCheck={false}
                />
                {state === "connected" && (
                    <IconButton
                        size="sm"
                        icon={Keyboard}
                        label="Show keyboard"
                        variant="floating"
                        className="absolute right-2 bottom-2 hidden pointer-coarse:inline-flex"
                        onClick={() => keyboard.current?.focus({ preventScroll: true })}
                    />
                )}
                {menu && (
                    <BrowserSelectMenu
                        key={menu.id}
                        menu={menu}
                        choose={(index) => {
                            stream.current?.input({ type: "menu", id: menu.id, index });
                            target.current?.focus({ preventScroll: true });
                        }}
                    />
                )}
                {asked && context && (
                    <BrowserPageActions
                        key={asked.id}
                        point={asked}
                        link={context.link}
                        image={context.image}
                        tabId={tabs?.selectedId ?? null}
                        tabs={tabs}
                        navigate={navigate}
                        clipboard={clipboard}
                    />
                )}
                {dialog && (
                    <BrowserPageDialog
                        key={dialog.id}
                        dialog={dialog}
                        answer={(accept, text) => {
                            stream.current?.input({
                                type: "dialog",
                                id: dialog.id,
                                accept,
                                text,
                            });
                            target.current?.focus({ preventScroll: true });
                        }}
                    />
                )}
            </div>
            {overlay &&
                createPortal(
                    <>
                        {(state === "disconnected" || state === "claiming") && (
                            <Button
                                icon={Unplug}
                                variant="primary"
                                busy={state === "claiming"}
                                className="pointer-events-auto absolute inset-x-0 top-3 mx-auto w-fit shadow"
                                onClick={() => {
                                    claim.current = true;
                                    setState("claiming");
                                    setAttempt((value) => value + 1);
                                }}
                            >
                                {state === "claiming"
                                    ? "Connecting…"
                                    : "Use controls here"}
                            </Button>
                        )}
                        {state === "connected" && (
                            <BrowserClipboard
                                accessId={accessId}
                                epoch={epoch}
                                target={target}
                                keyboard={keyboard}
                                onControlsChange={onControlsChange}
                            />
                        )}
                    </>,
                    overlay
                )}
        </>
    );
}
