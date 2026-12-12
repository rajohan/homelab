import { httpOperations } from "@homelab/contracts/generated/http";

import { type BrowserConsoleBatch, browserConsoleBatch } from "./browserConsole";

/** Message kinds of the server browser's stream: a four-byte length, this byte, then the body. */
const kind = {
    hello: 1,
    picture: 2,
    status: 3,
    console: 4,
    drawn: 16,
    input: 32,
} as const;
/** No message is larger: a picture is at most 2 MiB. */
const largest = 4 * 1024 * 1024;

export interface BrowserStreamMenu {
    readonly id: number;
    readonly x: number;
    readonly y: number;
    readonly selected: number;
    readonly options: readonly {
        readonly label: string;
        readonly disabled: boolean;
        readonly group: string | null;
    }[];
}
export interface BrowserStreamDialog {
    /** Names this dialog in the answer to it. */
    readonly id: number;
    /** The site that asks. */
    readonly origin: string;
    readonly kind: string;
    readonly message: string;
    readonly value: string;
}
/** What surrounds the picture: the page size, pointers, and what the page waits for. */
export interface BrowserStreamStatus {
    readonly width: number;
    readonly height: number;
    readonly cursor: string;
    readonly agent: {
        readonly x: number;
        readonly y: number;
        readonly serial: number;
    } | null;
    readonly dialog: BrowserStreamDialog | null;
    readonly menu: BrowserStreamMenu | null;
    /** Page actions for the viewer that asked with this number. */
    readonly context: {
        readonly id: number;
        readonly link: string | null;
        readonly image: string | null;
    } | null;
    readonly crashed: boolean;
    /** Mira was kept out of the tab on show while the operator enters a secret. */
    readonly shield: boolean;
}
export type BrowserStreamInput =
    | {
          readonly type: "pointer";
          readonly phase: "move" | "down" | "up";
          readonly x: number;
          readonly y: number;
          readonly button: number;
          readonly buttons: number;
          readonly count: number;
          readonly modifiers: number;
      }
    | {
          readonly type: "wheel";
          readonly x: number;
          readonly y: number;
          readonly deltaX: number;
          readonly deltaY: number;
          readonly modifiers: number;
      }
    | {
          readonly type: "key";
          readonly down: boolean;
          readonly key: string;
          readonly code: string;
          readonly keyCode: number;
          readonly text: string | null;
          readonly modifiers: number;
          readonly repeat: boolean;
          readonly location: number;
      }
    | { readonly type: "text"; readonly text: string }
    | {
          readonly type: "dialog";
          readonly id: number;
          readonly accept: boolean;
          readonly text: string | null;
      }
    | { readonly type: "menu"; readonly id: number; readonly index: number | null }
    | {
          readonly type: "context";
          readonly id: number;
          readonly x: number;
          readonly y: number;
      };

export interface BrowserStreamPicture {
    readonly sequence: number;
    readonly width: number;
    readonly height: number;
    readonly jpeg: Uint8Array<ArrayBuffer>;
}
export interface BrowserStream {
    /** Tell the browser that a picture was drawn, so it sends the next. */
    readonly drawn: (sequence: number) => void;
    readonly input: (event: BrowserStreamInput) => void;
    readonly close: () => void;
}

function record(value: unknown): value is Record<string, unknown> {
    return typeof value === "object" && value !== null;
}
function text(value: unknown): value is string {
    return typeof value === "string";
}
function count(value: unknown): value is number {
    return typeof value === "number" && Number.isFinite(value);
}
function menu(value: unknown): BrowserStreamMenu | null {
    if (
        !record(value) ||
        !count(value.id) ||
        !count(value.x) ||
        !count(value.y) ||
        !count(value.selected) ||
        !Array.isArray(value.options)
    )
        return null;
    const options = [];
    for (const option of value.options) {
        if (!record(option) || !text(option.label)) return null;
        options.push({
            label: option.label,
            disabled: option.disabled === true,
            group: text(option.group) ? option.group : null,
        });
    }
    return { id: value.id, x: value.x, y: value.y, selected: value.selected, options };
}
function consoleLines(bytes: Uint8Array): BrowserConsoleBatch | null {
    try {
        return browserConsoleBatch(JSON.parse(new TextDecoder().decode(bytes)));
    } catch {
        return null;
    }
}
function status(bytes: Uint8Array): BrowserStreamStatus | null {
    let value: unknown;
    try {
        value = JSON.parse(new TextDecoder().decode(bytes));
    } catch {
        return null;
    }
    if (
        !record(value) ||
        !count(value.width) ||
        !count(value.height) ||
        !text(value.cursor)
    )
        return null;
    const agent = value.agent;
    const dialog = value.dialog;
    const context = value.context;
    return {
        width: value.width,
        height: value.height,
        cursor: value.cursor,
        agent:
            record(agent) && count(agent.x) && count(agent.y) && count(agent.serial)
                ? { x: agent.x, y: agent.y, serial: agent.serial }
                : null,
        dialog:
            record(dialog) &&
            count(dialog.id) &&
            text(dialog.kind) &&
            text(dialog.message) &&
            text(dialog.value)
                ? {
                      id: dialog.id,
                      origin: text(dialog.origin) ? dialog.origin : "",
                      kind: dialog.kind,
                      message: dialog.message,
                      value: dialog.value,
                  }
                : null,
        menu: menu(value.menu),
        context:
            record(context) && count(context.id)
                ? {
                      id: context.id,
                      link: text(context.link) ? context.link : null,
                      image: text(context.image) ? context.image : null,
                  }
                : null,
        crashed: value.crashed === true,
        shield: value.shield === true,
    };
}

/** Open one stream of the server browser and split its bytes into messages.
 * @param query - The session, and for an input stream its control period and claim.
 * @param handlers - Called for the greeting, each picture, each status, new console lines and the end.
 * @returns Senders for the two messages a viewer writes, and a way to end the stream.
 */
export function openBrowserStream(
    query: Readonly<Record<string, string>>,
    handlers: {
        readonly hello: () => void;
        readonly picture?: (picture: BrowserStreamPicture) => void;
        readonly status?: (status: BrowserStreamStatus) => void;
        /** New console lines of the tab on show. */
        readonly console?: (lines: BrowserConsoleBatch) => void;
        readonly closed: () => void;
    }
): BrowserStream {
    const url = new URL(httpOperations.browserDisplay.path, location.href);
    url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
    for (const [name, value] of Object.entries(query)) url.searchParams.set(name, value);
    const socket = new WebSocket(url, "binary");
    socket.binaryType = "arraybuffer";
    let pieces: Uint8Array[] = [];
    let held = 0;
    // Copy the next bytes of the stream, and optionally remove them from it.
    const take = (size: number, remove: boolean) => {
        const bytes = new Uint8Array(size);
        let filled = 0;
        let used = 0;
        for (const piece of pieces) {
            if (filled === size) break;
            const part = piece.subarray(0, size - filled);
            bytes.set(part, filled);
            filled += part.length;
            if (part.length === piece.length) used++;
            else if (remove) pieces[used] = piece.subarray(part.length);
        }
        if (remove) {
            pieces = pieces.slice(used);
            held -= size;
        }
        return bytes;
    };
    const send = (type: number, body: Uint8Array) => {
        if (socket.readyState !== WebSocket.OPEN) return;
        const message = new Uint8Array(5 + body.length);
        new DataView(message.buffer).setUint32(0, 1 + body.length);
        message[4] = type;
        message.set(body, 5);
        socket.send(message);
    };
    const read = (type: number, body: Uint8Array<ArrayBuffer>) => {
        if (type === kind.hello) {
            handlers.hello();
        } else if (type === kind.picture && body.length > 8) {
            const head = new DataView(body.buffer, body.byteOffset, 8);
            handlers.picture?.({
                sequence: head.getUint32(0),
                width: head.getUint16(4),
                height: head.getUint16(6),
                jpeg: body.slice(8),
            });
        } else if (type === kind.status) {
            const value = status(body);
            if (value) handlers.status?.(value);
        } else if (type === kind.console) {
            const value = consoleLines(body);
            if (value) handlers.console?.(value);
        }
    };
    socket.addEventListener("message", (event) => {
        if (!(event.data instanceof ArrayBuffer)) return;
        // A picture arrives in many pieces: join them once, when the last one is here.
        pieces.push(new Uint8Array(event.data));
        held += event.data.byteLength;
        while (held >= 5) {
            const head = take(5, false);
            const size = new DataView(head.buffer).getUint32(0);
            if (size < 1 || size > largest) {
                socket.close();
                return;
            }
            if (held < 4 + size) return;
            take(5, true);
            read(head[4] ?? 0, take(size - 1, true));
        }
    });
    socket.addEventListener("close", () => handlers.closed());
    return {
        drawn: (sequence) => {
            const body = new Uint8Array(4);
            new DataView(body.buffer).setUint32(0, sequence);
            send(kind.drawn, body);
        },
        input: (event) =>
            send(kind.input, new TextEncoder().encode(JSON.stringify(event))),
        close: () => socket.close(),
    };
}
