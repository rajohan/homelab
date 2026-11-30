import type { DesktopBrowserPageInput } from "@homelab/contracts/miraDesktopBrowserView";

/** Serialize input for a single displayed document without building up obsolete pointer positions.
 * @param request - Send one operation bound to the original grant, tab and document.
 * @param disconnected - Let the viewer reconnect after a failed or overloaded input stream.
 * @param signal - Stop accepting input when this document or controller leaves the pane.
 * @returns An event sink that preserves button transitions and never replays uncertain input.
 */
export function desktopBrowserInputQueue(
    request: (input: DesktopBrowserPageInput) => Promise<void>,
    disconnected: () => void,
    signal: AbortSignal
) {
    const pending: DesktopBrowserPageInput[] = [];
    let sending = false;
    let stopped = false;
    let cancel:
        | Extract<DesktopBrowserPageInput, { action: "pointer_cancel" }>
        | undefined;

    const release = async () => {
        const last = cancel;
        cancel = undefined;
        if (last) await request(last).catch(() => {});
    };
    const stop = () => {
        stopped = true;
        pending.length = 0;
        // Let any outstanding press finish before canceling it on its original document.
        if (!sending) void release();
    };
    signal.addEventListener("abort", stop, { once: true });
    const flush = async () => {
        if (sending || stopped) return;
        sending = true;
        try {
            while (pending.length > 0 && !stopped) {
                const next = pending.shift()!;
                if (next.action === "pointer_down")
                    cancel = {
                        action: "pointer_cancel",
                        gestureId: next.gestureId,
                        x: next.x,
                        y: next.y,
                    };
                await request(next);
                if (
                    (next.action === "pointer_up" || next.action === "pointer_cancel") &&
                    next.gestureId === cancel?.gestureId
                )
                    cancel = undefined;
            }
        } catch {
            if (!stopped) {
                stop();
                disconnected();
            }
        } finally {
            sending = false;
            if (stopped) await release();
        }
    };
    return (input: DesktopBrowserPageInput) => {
        if (stopped || signal.aborted) return;
        const last = pending.at(-1);
        if (
            (input.action === "move" && last?.action === "move") ||
            (input.action === "pointer_move" &&
                last?.action === "pointer_move" &&
                last.gestureId === input.gestureId)
        ) {
            pending[pending.length - 1] = input;
        } else if (
            input.action === "type_text" &&
            last?.action === "type_text" &&
            last.text.length + input.text.length <= 4000
        ) {
            last.text += input.text;
        } else if (
            input.action === "scroll" &&
            last?.action === "scroll" &&
            input.x === last.x &&
            input.y === last.y
        ) {
            last.deltaX = Math.max(-2400, Math.min(2400, last.deltaX + input.deltaX));
            last.deltaY = Math.max(-2400, Math.min(2400, last.deltaY + input.deltaY));
        } else if (pending.length >= 32) {
            stop();
            disconnected();
            return;
        } else {
            pending.push(input);
        }
        void flush();
    };
}
