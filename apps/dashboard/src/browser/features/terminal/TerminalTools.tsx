import { Button, Modal } from "@homelab/ui";
import { type RefObject, useEffect, useRef, useState } from "react";

import type { TerminalController } from "./terminalController";
import { terminalPasteIssue } from "./terminalPaste";

/**
 * Offer clipboard actions on a long press and scroll local history on a swipe.
 * @param props - Live terminal references.
 * @param props.controller - Controller for this shell.
 * @param props.container - Surface receiving touch gestures.
 * @returns The contextual clipboard menu while open.
 */
export function TerminalTools({
    controller,
    container,
}: {
    readonly controller: RefObject<TerminalController | null>;
    readonly container: RefObject<HTMLDivElement | null>;
}) {
    const [output, setOutput] = useState<string>();
    const [paste, setPaste] = useState<string>();
    const [manual, setManual] = useState(false);
    const request = useRef(0);
    const selection = useRef<HTMLTextAreaElement>(null);
    useEffect(() => {
        const element = container.current;
        if (!element) return;
        let timer: ReturnType<typeof setTimeout> | undefined;
        let origin: Touch | undefined;
        let y = 0;
        let moved = false;
        const cancel = () => {
            clearTimeout(timer);
            origin = undefined;
        };
        const start = (event: TouchEvent) => {
            cancel();
            if (event.touches.length !== 1) return;
            origin = event.touches.item(0) ?? undefined;
            if (!origin) return;
            y = origin.clientY;
            moved = false;
            timer = setTimeout(() => {
                if (element.getClientRects().length > 0)
                    setOutput(controller.current?.copyText());
                cancel();
            }, 500);
        };
        const move = (event: TouchEvent) => {
            const touch = event.touches.item(0);
            if (!origin || !touch || event.touches.length !== 1) return;
            if (
                !moved &&
                Math.hypot(
                    touch.clientX - origin.clientX,
                    touch.clientY - origin.clientY
                ) < 9
            )
                return;
            clearTimeout(timer);
            moved = true;
            if (event.cancelable) event.preventDefault();
            event.stopPropagation();
            const lines = Math.trunc((y - touch.clientY) / 18);
            if (lines) {
                controller.current?.scroll(lines);
                y -= lines * 18;
            }
        };
        const menu = (event: MouseEvent) => {
            if (
                origin ||
                (event instanceof PointerEvent && event.pointerType === "touch")
            )
                event.preventDefault();
        };
        element.addEventListener("touchstart", start, true);
        element.addEventListener("touchmove", move, { capture: true, passive: false });
        element.addEventListener("touchend", cancel, true);
        element.addEventListener("touchcancel", cancel, true);
        element.addEventListener("contextmenu", menu, true);
        return () => {
            cancel();
            element.removeEventListener("touchstart", start, true);
            element.removeEventListener("touchmove", move, true);
            element.removeEventListener("touchend", cancel, true);
            element.removeEventListener("touchcancel", cancel, true);
            element.removeEventListener("contextmenu", menu, true);
        };
    }, [container, controller]);
    if (output === undefined) return null;
    const issue = paste && terminalPasteIssue(paste);
    function close() {
        request.current++;
        setOutput(undefined);
        setPaste(undefined);
        setManual(false);
    }
    async function copyText(text: string) {
        const id = ++request.current;
        const field = selection.current;
        const selected = field && text.slice(field.selectionStart, field.selectionEnd);
        try {
            await navigator.clipboard.writeText(selected || text);
            if (request.current === id) close();
        } catch {
            if (request.current === id) setManual(true);
        }
    }
    async function readText() {
        const id = ++request.current;
        try {
            const value = await navigator.clipboard.readText();
            if (request.current === id) setPaste(value);
        } catch {
            if (request.current === id) setPaste("");
        }
    }
    return (
        <Modal title="Terminal" onClose={close}>
            <div className="space-y-2">
                {paste === undefined ? (
                    <>
                        <textarea
                            ref={selection}
                            aria-label="Terminal selection or visible output"
                            className="w-full bg-primary-900 p-2 font-mono text-base"
                            readOnly
                            rows={4}
                            value={output}
                        />
                        {manual && (
                            <p>Select the text above and use your device’s Copy menu.</p>
                        )}
                        <div className="flex gap-2">
                            <Button
                                disabled={!output}
                                onClick={() => void copyText(output)}
                            >
                                Copy
                            </Button>
                            <Button onClick={() => void readText()}>Paste</Button>
                        </div>
                    </>
                ) : (
                    <>
                        <textarea
                            aria-label="Paste one line"
                            aria-invalid={Boolean(issue)}
                            placeholder="Paste one line here"
                            className="w-full bg-primary-900 p-2 font-mono text-base"
                            rows={3}
                            autoCapitalize="none"
                            autoComplete="off"
                            spellCheck={false}
                            value={paste}
                            onChange={(event) => setPaste(event.currentTarget.value)}
                        />
                        {issue && <p role="alert">{issue}</p>}
                        <Button
                            disabled={!paste || Boolean(issue)}
                            onClick={() => {
                                controller.current?.paste(paste);
                                close();
                            }}
                        >
                            Insert
                        </Button>
                    </>
                )}
            </div>
        </Modal>
    );
}
