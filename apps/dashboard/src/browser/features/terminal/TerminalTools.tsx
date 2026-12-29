import { type RefObject, useEffect, useState } from "react";

import type { TerminalController } from "./terminalController";
import { terminalPasteIssue } from "./terminalPaste";

/**
 * Keep native touch selection and clipboard actions on the visible terminal.
 * @param props - Live terminal references.
 * @param props.controller - Controller for this shell.
 * @param props.container - Surface receiving touch gestures.
 * @returns Feedback for a rejected paste.
 */
export function TerminalTools({
    controller,
    container,
}: {
    readonly controller: RefObject<TerminalController | null>;
    readonly container: RefObject<HTMLDivElement | null>;
}) {
    const [issue, setIssue] = useState<string>();
    useEffect(() => {
        const element = container.current;
        if (!element) return;
        const rows = element.querySelector<HTMLElement>(".xterm-rows");
        const listeners = new AbortController();
        const capture = { capture: true, signal: listeners.signal };
        let touchMode = false;
        let origin: Touch | undefined;
        let started = 0;
        let y = 0;
        let moved = false;
        function selection() {
            const range = document.getSelection();
            return range && !range.isCollapsed && rows?.contains(range.anchorNode)
                ? range
                : undefined;
        }
        // Touch platforms offer Paste only on editable targets. Keep xterm's
        // renderer in charge of the text, including while a menu is open.
        function touch(active: boolean) {
            if (active === touchMode) return;
            touchMode = active;
            if (!rows) return;
            if (active) {
                rows.removeAttribute("aria-hidden");
                rows.setAttribute("aria-label", "Terminal output");
                rows.tabIndex = -1;
                rows.inputMode = "none";
                rows.spellcheck = false;
                rows.autocapitalize = "off";
                rows.setAttribute("autocorrect", "off");
                rows.setAttribute("contenteditable", "plaintext-only");
            } else {
                selection()?.removeAllRanges();
                if (document.activeElement === rows) rows.blur();
                for (const name of [
                    "aria-label",
                    "tabindex",
                    "inputmode",
                    "spellcheck",
                    "autocapitalize",
                    "autocorrect",
                    "contenteditable",
                ])
                    rows.removeAttribute(name);
                rows.setAttribute("aria-hidden", "true");
            }
        }
        const start = (event: TouchEvent) => {
            touch(true);
            setIssue(undefined);
            origin =
                event.touches.length === 1
                    ? (event.touches.item(0) ?? undefined)
                    : undefined;
            if (!origin) return;
            started = event.timeStamp;
            y = origin.clientY;
            moved = false;
        };
        const move = (event: TouchEvent) => {
            const point = event.touches.item(0);
            if (!origin || !point || event.touches.length !== 1) return;
            if (!moved && (selection() || event.timeStamp - started >= 400)) {
                origin = undefined;
                return;
            }
            if (
                !moved &&
                Math.hypot(
                    point.clientX - origin.clientX,
                    point.clientY - origin.clientY
                ) < 9
            )
                return;
            moved = true;
            if (event.cancelable) event.preventDefault();
            event.stopPropagation();
            const lines = Math.trunc((y - point.clientY) / 18);
            if (lines) {
                controller.current?.scroll(lines);
                y -= lines * 18;
            }
        };
        const end = (event: TouchEvent) => {
            if (origin && !moved && event.timeStamp - started < 400 && !selection()) {
                if (event.cancelable) event.preventDefault();
                controller.current?.focus();
            }
            origin = undefined;
        };
        const paste = (event: ClipboardEvent) => {
            if (!touchMode && event.target !== rows) return;
            event.preventDefault();
            event.stopPropagation();
            const text = event.clipboardData?.getData("text/plain");
            const error = text ? terminalPasteIssue(text) : "Paste plain text.";
            setIssue(error);
            if (text && !error) {
                selection()?.removeAllRanges();
                controller.current?.paste(text);
            }
        };
        element.addEventListener(
            "pointerdown",
            (event) => touch(event.pointerType === "touch"),
            capture
        );
        element.addEventListener("touchstart", start, capture);
        element.addEventListener("touchmove", move, { ...capture, passive: false });
        element.addEventListener("touchend", end, { ...capture, passive: false });
        element.addEventListener(
            "touchcancel",
            () => {
                origin = undefined;
            },
            capture
        );
        element.addEventListener(
            "contextmenu",
            (event) => {
                if (touchMode) event.stopPropagation();
            },
            capture
        );
        element.addEventListener(
            "copy",
            (event) => {
                if (selection()) event.stopPropagation();
            },
            capture
        );
        rows?.addEventListener("beforeinput", (event) => event.preventDefault(), capture);
        rows?.addEventListener("drop", (event) => event.preventDefault(), capture);
        element.addEventListener("paste", paste, capture);
        return () => {
            listeners.abort();
            touch(false);
        };
    }, [container, controller]);
    if (!issue) return null;
    return (
        <p
            role="alert"
            className="border-t border-primary-700 bg-primary-800 px-3 py-2 text-sm text-red-300"
        >
            {issue}
        </p>
    );
}
