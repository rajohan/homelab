import { type IdentityClient, IdentityError } from "@homelab/ui/identity/client";
import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";

import {
    closeTerminal,
    connectTerminal,
    requiresTerminalProof,
    type TerminalClosed,
    type TerminalEnd,
    TerminalError,
    type TerminalLink,
    type TerminalReady,
    type TerminalRequest,
} from "./terminalConnection";
import { terminalPasteIssue } from "./terminalPaste";
import { terminalFont, terminalTheme } from "./terminalTheme";

export type TerminalStatus =
    | { readonly phase: "connecting"; readonly resuming: boolean }
    | { readonly phase: "live" }
    /** The shell may still be running; resuming asks for recent verification. */
    | { readonly phase: "paused"; readonly message: string }
    /** The shell keeps running, hidden until the operator verifies again. */
    | { readonly phase: "locked" }
    /** No shell is attached to this view any more. */
    | { readonly phase: "ended"; readonly message: string; readonly started: boolean };

// The terminal host rejects sizes outside these bounds.
const MAX_COLUMNS = 500;
const MAX_ROWS = 200;
// Automatic reconnection gives up after about 7.5 seconds of failed attempts.
const RETRIES = 4;
// A view that stayed attached this long resets the retry budget.
const STABLE = 10_000;
// The shell locks after a minute or more without use, so reporting use this often is
// enough.
const ACTIVITY = 20_000;

const closedReasons = {
    signedOut: "The dashboard sign-in ended, so the shell was closed.",
    expired: "The shell was closed after it stayed disconnected.",
    stopped: "The terminal host stopped, so the shell was closed.",
    ended: "The shell was closed in another view.",
} as const;

function sizeOf(terminal: Terminal) {
    return { cols: terminal.cols, rows: terminal.rows };
}

/** Run one xterm.js view of a shell and keep it attached across brief disconnects. */
export class TerminalController {
    readonly #element: HTMLElement;
    readonly #terminal: Terminal;
    readonly #fit = new FitAddon();
    readonly #observer: ResizeObserver;
    readonly #identity: IdentityClient;
    readonly #lifetime = new AbortController();
    readonly #target: string;
    readonly #status: (status: TerminalStatus) => void;
    readonly #attached: (ready: TerminalReady) => void;
    readonly #reclaims: (view: string) => boolean;
    /** Lets the terminal host tell this view's own lost connection from another view. */
    readonly #view = crypto.randomUUID();
    #session: string | undefined;
    #offset = 0;
    #link: TerminalLink | undefined;
    #attempt = 0;
    /** Cancels the latest connection attempt when a newer one starts. */
    #pending: AbortController | undefined;
    /** Settles once the latest connection attempt has attached or failed. */
    #settled: Promise<void>;
    #failures = 0;
    #connectedAt = 0;
    #timer: ReturnType<typeof setTimeout> | undefined;
    /** Another shell of this sign-in took input; selecting this one takes it back. */
    #switched = false;
    /** An automatic reconnection is scheduled or running. It does not take input
     * from another shell, so selecting this one makes it a chosen resume.
     */
    #retrying = false;
    /** When the operator's use of the shell was last reported to the terminal host. */
    #reported = -Infinity;

    /**
     * Mount a terminal and open or resume its shell on the next task.
     * @param element - An empty element with a definite size.
     * @param identity - The dashboard identity client, for recent-verification prompts.
     * @param start - The configured target, and the shell to resume if there is one.
     * @param start.target - The configured target's identifier.
     * @param start.session - A running shell of this sign-in to attach to.
     * @param start.take - Whether the operator chose that shell. Otherwise it does not
     * take the shell from another view or input from another shell, and waits until
     * the operator selects it.
     * @param events - Report status changes and each attachment.
     * @param events.status - Called whenever the connection status changes.
     * @param events.ready - Called after each successful attachment.
     * @param events.switched - Called when another view of this sign-in took input
     * from this shell. Returns whether this view takes it back.
     */
    constructor(
        element: HTMLElement,
        identity: IdentityClient,
        start: {
            readonly target: string;
            readonly session?: string | undefined;
            readonly take: boolean;
        },
        events: {
            readonly status: (status: TerminalStatus) => void;
            readonly ready: (ready: TerminalReady) => void;
            readonly switched: (view: string) => boolean;
        }
    ) {
        this.#element = element;
        this.#identity = identity;
        this.#target = start.target;
        this.#session = start.session;
        this.#status = events.status;
        this.#attached = events.ready;
        this.#reclaims = events.switched;
        this.#terminal = new Terminal({
            cursorBlink: true,
            fontFamily: terminalFont,
            fontSize: 13,
            lineHeight: 1.15,
            scrollback: 5000,
            theme: terminalTheme,
        });
        this.#terminal.loadAddon(this.#fit);
        this.#terminal.open(element);
        this.#terminal.attachCustomKeyEventHandler((event) => this.#key(event));
        this.#terminal.onData((data) => this.#link?.input(data));
        this.#terminal.onBinary((data) =>
            this.#link?.input(Uint8Array.from(data, (char) => char.codePointAt(0) ?? 0))
        );
        this.#terminal.onResize(({ cols, rows }) => this.#link?.resize(cols, rows));
        // Only the operator's own keys, pastes and pointer count as use. Terminal data
        // does not, because programs make the terminal answer by itself.
        for (const type of ["keydown", "paste", "pointerdown", "wheel"])
            element.addEventListener(type, () => this.#used(), {
                capture: true,
                passive: true,
                signal: this.#lifetime.signal,
            });
        this.#observer = new ResizeObserver(() => this.#fitView());
        this.#observer.observe(element);
        this.#fitView();
        // A Strict Mode probe mount is disposed before this runs, so it never opens a shell.
        const chosen = start.session === undefined || start.take;
        this.#settled = new Promise((resolve) => {
            this.#timer = setTimeout(() => resolve(this.#start(chosen)), 0);
        });
    }

    /** Ask for recent verification if needed and attach to the same shell again. */
    resume() {
        this.#failures = 0;
        void this.#start(true);
    }

    /** Give this shell input when the operator selects it: take input back from
     * another shell of this sign-in, or turn an automatic reconnection into a chosen
     * resume. Both attach again, which asks for recent verification like opening one.
     */
    activate() {
        if (this.#switched || this.#retrying) this.resume();
    }

    /** Start a new shell on the same target in this view. */
    reopen() {
        this.#session = undefined;
        this.#offset = 0;
        this.#failures = 0;
        this.#terminal.reset();
        void this.#start(true);
    }

    /**
     * Identify this view to the page.
     * @returns The ID the terminal host reports to views this one took input from.
     */
    get view() {
        return this.#view;
    }

    /** Move keyboard focus into the terminal. */
    focus() {
        this.#terminal.focus();
    }

    /**
     * End this view's shell for good, attached or not. A connection attempt on its
     * way settles first, so a shell the terminal host is still opening ends too
     * instead of running without a tab.
     * @returns Whether no shell of this view is left running, and the shell that was ended.
     */
    async close(): Promise<TerminalClosed> {
        let settled: Promise<void>;
        do {
            settled = this.#settled;
            await settled;
        } while (settled !== this.#settled);
        return closeTerminal(this.#session);
    }

    /** Detach without ending the shell; it stays available for the reconnection window. */
    dispose() {
        this.#lifetime.abort();
        clearTimeout(this.#timer);
        this.#observer.disconnect();
        this.#link?.detach();
        this.#link = undefined;
        this.#terminal.dispose();
    }

    /**
     * Scroll the local history without sending keys to the shell.
     * @param lines - Signed number of lines to move.
     */
    scroll(lines: number) {
        this.#terminal.scrollLines(lines);
    }

    /**
     * Collect shell output for native text selection.
     * @returns Selected text or the currently visible terminal rows.
     */
    copyText(): string {
        if (!this.#link) return "";
        if (this.#terminal.hasSelection()) return this.#terminal.getSelection();
        const buffer = this.#terminal.buffer.active;
        let text = "";
        for (let row = 0; row < this.#terminal.rows; row++) {
            const line = buffer.getLine(buffer.viewportY + row);
            if (row && !line?.isWrapped) text += "\n";
            text += line?.translateToString(true) ?? "";
        }
        return text.trimEnd();
    }

    /**
     * Paste reviewed text through xterm without pressing Enter.
     * @param value - A single line from the operator.
     */
    paste(value: string) {
        if (!this.#link || !value || terminalPasteIssue(value)) return;
        this.#used();
        this.#terminal.paste(value);
        this.#terminal.focus();
    }

    #fitView() {
        if (this.#element.clientWidth === 0 || this.#element.clientHeight === 0) return;
        const size = this.#fit.proposeDimensions();
        if (!size || !Number.isFinite(size.cols) || !Number.isFinite(size.rows)) return;
        const cols = Math.min(Math.max(size.cols, 2), MAX_COLUMNS);
        const rows = Math.min(Math.max(size.rows, 1), MAX_ROWS);
        if (cols !== this.#terminal.cols || rows !== this.#terminal.rows)
            this.#terminal.resize(cols, rows);
    }

    #used() {
        const now = performance.now();
        if (!this.#link || now - this.#reported < ACTIVITY) return;
        this.#reported = now;
        this.#link.activity();
    }

    #key(event: KeyboardEvent): boolean {
        if (
            event.type !== "keydown" ||
            !event.ctrlKey ||
            !event.shiftKey ||
            event.altKey ||
            event.metaKey
        )
            return true;
        // Ctrl+C belongs to the shell, so copying uses Ctrl+Shift+C as in desktop terminals.
        if (event.code === "KeyC") {
            if (this.#terminal.hasSelection())
                void navigator.clipboard
                    .writeText(this.#terminal.getSelection())
                    .catch(() => {});
            event.preventDefault();
            return false;
        }
        // Let the browser deliver its paste event, which the terminal reads.
        return event.code !== "KeyV";
    }

    #start(prompt: boolean) {
        this.#settled = this.#connect(prompt);
        return this.#settled;
    }

    async #connect(prompt: boolean) {
        clearTimeout(this.#timer);
        this.#switched = false;
        this.#retrying = !prompt;
        const attempt = ++this.#attempt;
        // A superseded attempt must not attach after this one. The terminal host also
        // refuses it by its attempt number if its request is already on the way.
        this.#pending?.abort();
        const pending = new AbortController();
        this.#pending = pending;
        const signal = AbortSignal.any([pending.signal, this.#lifetime.signal]);
        this.#link?.detach();
        this.#link = undefined;
        this.#status({ phase: "connecting", resuming: this.#session !== undefined });
        const view = { view: this.#view, attempt };
        const request: TerminalRequest =
            this.#session === undefined
                ? {
                      type: "open",
                      target: this.#target,
                      ...sizeOf(this.#terminal),
                      ...view,
                  }
                : {
                      type: "attach",
                      session: this.#session,
                      offset: this.#offset,
                      ...sizeOf(this.#terminal),
                      // Only a shell the operator chose takes the shell from another
                      // view or input from the sign-in's other shells.
                      take: prompt,
                      ...view,
                  };
        const current = () => attempt === this.#attempt && !signal.aborted;
        const handlers = {
            ready: (ready: TerminalReady) => {
                if (current()) this.#ready(ready, prompt);
            },
            output: (data: Uint8Array) => {
                if (!current()) return;
                this.#offset += data.length;
                this.#terminal.write(data);
            },
            end: (event: TerminalEnd) => {
                if (current()) this.#end(event);
            },
        };
        const operation = (cancel: AbortSignal) =>
            connectTerminal(request, handlers, AbortSignal.any([cancel, signal]));
        try {
            const link = prompt
                ? await this.#identity.verifiedOperation(
                      operation,
                      requiresTerminalProof,
                      signal
                  )
                : await operation(signal);
            if (!current()) {
                link.detach();
                return;
            }
            this.#link = link;
            // Attaching counts as use; the next key or click is reported again.
            this.#reported = -Infinity;
            // The view may have been resized while the security prompt was open.
            link.resize(this.#terminal.cols, this.#terminal.rows);
        } catch (error) {
            if (current()) this.#refused(error);
        }
    }

    #ready(ready: TerminalReady, prompt: boolean) {
        if (ready.reset || ready.offset !== this.#offset) this.#terminal.reset();
        this.#session = ready.session;
        this.#offset = ready.offset;
        this.#retrying = false;
        this.#connectedAt = performance.now();
        this.#attached(ready);
        this.#status({ phase: "live" });
        if (prompt && this.#element.checkVisibility()) this.#terminal.focus();
    }

    #pause(message: string) {
        this.#retrying = false;
        this.#status({ phase: "paused", message });
    }

    /** Wait until the operator selects this shell again.
     * @param reason - Which view or shell has input instead.
     */
    #yield(reason: string) {
        this.#pause(`${reason} Resume to use it here.`);
        this.#switched = true;
    }

    /** Hide what the shell showed until the operator verifies again. Resuming redraws
     * it from the output the terminal host retains.
     */
    #lock() {
        this.#retrying = false;
        this.#terminal.reset();
        this.#offset = 0;
        this.#status({ phase: "locked" });
    }

    #stop(message: string) {
        this.#retrying = false;
        const started = this.#session !== undefined || this.#offset > 0;
        this.#session = undefined;
        this.#status({ phase: "ended", message, started });
    }

    #end(event: TerminalEnd) {
        this.#link = undefined;
        if (performance.now() - this.#connectedAt > STABLE) this.#failures = 0;
        switch (event?.type) {
            case "exit": {
                this.#stop(
                    event.code === null
                        ? "The shell was stopped."
                        : `The shell exited with status ${event.code}.`
                );
                return;
            }
            case "closed": {
                // A late attempt of another tab on this page may take input after the
                // operator chose this one. The page then takes it back; a view in
                // another window keeps it.
                if (event.reason === "switched") {
                    if (event.view !== null && this.#reclaims(event.view)) this.resume();
                    else this.#yield("Another shell of this sign-in is in use.");
                } else if (event.reason === "replaced")
                    this.#pause("This shell was opened in another view.");
                else if (event.reason === "locked") this.#lock();
                else this.#stop(closedReasons[event.reason]);
                return;
            }
            case "error": {
                if (event.code === "UNAVAILABLE") this.#reconnect();
                else this.#pause(event.message);
                return;
            }
            default: {
                this.#reconnect();
            }
        }
    }

    #reconnect() {
        if (this.#failures >= RETRIES) {
            this.#pause("The connection to the shell was lost.");
            return;
        }
        this.#retrying = true;
        this.#status({ phase: "connecting", resuming: true });
        this.#timer = setTimeout(
            () => void this.#start(false),
            500 * 2 ** this.#failures
        );
        this.#failures++;
    }

    #refused(error: unknown) {
        const resuming = this.#session !== undefined;
        if (error instanceof IdentityError && error.code === "CANCELLED") {
            if (resuming) this.#pause("Verify your identity to resume this shell.");
            else this.#stop("Security verification was cancelled.");
            return;
        }
        if (!(error instanceof TerminalError)) {
            if (resuming) this.#reconnect();
            else this.#stop("The terminal could not be opened.");
            return;
        }
        switch (error.code) {
            case "STEP_UP_REQUIRED": {
                this.#pause("Verify your identity to resume this shell.");
                return;
            }
            case "IN_USE": {
                this.#yield(error.message);
                return;
            }
            case "LOCKED": {
                // The shell locked while this view was away. Hide what it showed.
                this.#lock();
                return;
            }
            case "NOT_FOUND": {
                this.#stop(resuming ? "The shell is no longer running." : error.message);
                return;
            }
            case "UNAVAILABLE": {
                if (resuming) this.#reconnect();
                else this.#stop(error.message);
                return;
            }
            default: {
                if (resuming) this.#pause(error.message);
                else this.#stop(error.message);
            }
        }
    }
}
