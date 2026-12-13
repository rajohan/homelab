import { type HttpContracts, httpOperations } from "@homelab/contracts/generated/http";
import {
    checkTerminalSessionClient,
    checkTerminalSessionServer,
} from "@homelab/contracts/generated/httpValidators";

type ClientMessage = HttpContracts["terminalSession"]["client"];
type ServerMessage = HttpContracts["terminalSession"]["server"];
export type TerminalRequest = Extract<ClientMessage, { type: "open" | "attach" }>;
export type TerminalReady = Extract<ServerMessage, { type: "ready" }>;
/** Why a view ended. `null` means the connection dropped without an explanation. */
export type TerminalEnd = Exclude<ServerMessage, { type: "ready" }> | null;
export type TerminalErrorCode = Extract<ServerMessage, { type: "error" }>["code"];

/** The terminal host refused to start or resume a shell. */
export class TerminalError extends Error {
    readonly code: TerminalErrorCode;

    /** Keep the protocol code so callers can offer the right recovery.
     * @param code - The terminal protocol's error code.
     * @param message - The operator-facing explanation.
     */
    constructor(code: TerminalErrorCode, message: string) {
        super(message);
        this.name = "TerminalError";
        this.code = code;
    }
}

/** Recognize the one refusal that a fresh security verification can fix.
 * @param error - A failure from {@link connectTerminal}.
 * @returns Whether the dashboard should ask for recent MFA and retry once.
 */
export function requiresTerminalProof(error: unknown): boolean {
    return error instanceof TerminalError && error.code === "STEP_UP_REQUIRED";
}

/** What closing a tab did. */
export interface TerminalClosed {
    /** Whether no shell of the tab is left running. */
    readonly ended: boolean;
    /** The shell that was ended, if the tab had one. */
    readonly shell?: string;
}

/** End a shell of this sign-in, attached to a view or not. Ending only takes access
 * away, so it needs no recent verification.
 * @param session - The shell to end.
 * @returns Whether the shell is gone, including when it had already ended.
 */
export async function endTerminal(session: string): Promise<boolean> {
    const request: HttpContracts["terminalEnd"]["input"] = { session };
    try {
        const response = await fetch(httpOperations.terminalEnd.path, {
            method: httpOperations.terminalEnd.method,
            credentials: "same-origin",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify(request),
        });
        return response.ok || response.status === 404;
    } catch {
        return false;
    }
}

/** End a tab's shell if it has one.
 * @param session - The shell the tab knows, if any.
 * @returns Whether no shell of the tab is left running, and the shell that was ended.
 */
export async function closeTerminal(
    session: string | undefined
): Promise<TerminalClosed> {
    if (session === undefined) return { ended: true };
    return { ended: await endTerminal(session), shell: session };
}

// The server accepts messages up to 64 KiB; large pastes are split well below that.
const CHUNK = 16 * 1024;
const encoder = new TextEncoder();

/** An attached view of one shell. Output and the final event go to the handlers given
 * to {@link connectTerminal}.
 */
export class TerminalLink {
    readonly #socket: WebSocket;

    /** Wrap a socket that has already received `ready`.
     * @param socket - The open terminal WebSocket.
     */
    constructor(socket: WebSocket) {
        this.#socket = socket;
    }

    #send(data: string | Uint8Array<ArrayBuffer>) {
        if (this.#socket.readyState === WebSocket.OPEN) this.#socket.send(data);
    }

    #control(message: ClientMessage) {
        if (checkTerminalSessionClient(message)) this.#send(JSON.stringify(message));
    }

    /** Send keyboard input or pasted text.
     * @param data - Text from the terminal, or raw bytes for binary key sequences.
     */
    input(data: string | Uint8Array<ArrayBuffer>) {
        const bytes = typeof data === "string" ? encoder.encode(data) : data;
        for (let start = 0; start < bytes.length; start += CHUNK)
            this.#send(bytes.slice(start, start + CHUNK));
    }

    /** Tell the remote terminal its new size.
     * @param cols - Columns that fit the view.
     * @param rows - Rows that fit the view.
     */
    resize(cols: number, rows: number) {
        this.#control({ type: "resize", cols, rows });
    }

    /** Tell the terminal host that the operator used the shell, which keeps it from
     * locking. Output and automatic terminal replies must not call this.
     */
    activity() {
        this.#control({ type: "activity" });
    }

    /** Leave the shell running for the reconnection window and drop this view. */
    detach() {
        this.#socket.close(1000);
    }
}

/**
 * Open or resume a shell over the dashboard's terminal WebSocket.
 * @param request - The first message: open a target or attach to a running shell.
 * @param handlers - Receive the ready state, output bytes and the end of the view.
 * @param handlers.ready - Called once the shell is attached, before any output.
 * @param handlers.output - Called with each chunk of terminal output.
 * @param handlers.end - Called once when an attached view ends.
 * @param signal - Abandon the attempt before the shell is attached.
 * @returns The attached link, or a {@link TerminalError} when the host refused.
 */
export function connectTerminal(
    request: TerminalRequest,
    handlers: {
        readonly ready: (ready: TerminalReady) => void;
        readonly output: (data: Uint8Array) => void;
        readonly end: (event: TerminalEnd) => void;
    },
    signal: AbortSignal
): Promise<TerminalLink> {
    return new Promise((resolve, reject) => {
        signal.throwIfAborted();
        if (!checkTerminalSessionClient(request)) {
            reject(
                new TerminalError("BAD_REQUEST", "The terminal size is not supported.")
            );
            return;
        }
        const url = new URL(httpOperations.terminalSession.path, location.href);
        url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
        const socket = new WebSocket(url, httpOperations.terminalSession.subprotocol);
        socket.binaryType = "arraybuffer";
        let attached = false;
        let finished = false;
        const abandon = () => {
            if (finished) return;
            finished = true;
            socket.close();
            reject(new DOMException("The terminal request was cancelled.", "AbortError"));
        };
        signal.addEventListener("abort", abandon, { once: true });
        const finish = (event: TerminalEnd) => {
            if (finished) return;
            finished = true;
            signal.removeEventListener("abort", abandon);
            if (attached) handlers.end(event);
            else if (event?.type === "error")
                reject(new TerminalError(event.code, event.message));
            else
                reject(
                    new TerminalError("UNAVAILABLE", "The terminal connection closed.")
                );
        };
        socket.addEventListener("open", () => {
            if (!finished) socket.send(JSON.stringify(request));
        });
        socket.addEventListener("message", (event: MessageEvent<unknown>) => {
            if (finished) return;
            if (event.data instanceof ArrayBuffer) {
                if (attached) handlers.output(new Uint8Array(event.data));
                return;
            }
            let message: unknown;
            try {
                message = JSON.parse(String(event.data));
            } catch {
                message = undefined;
            }
            if (
                !checkTerminalSessionServer(message) ||
                (attached && message.type === "ready")
            ) {
                finish({
                    type: "error",
                    code: "UNAVAILABLE",
                    message: "The terminal sent an unexpected message.",
                });
                socket.close();
                return;
            }
            if (message.type === "ready") {
                attached = true;
                signal.removeEventListener("abort", abandon);
                handlers.ready(message);
                resolve(new TerminalLink(socket));
                return;
            }
            finish(message);
            socket.close();
        });
        socket.addEventListener("close", () => finish(null));
    });
}
