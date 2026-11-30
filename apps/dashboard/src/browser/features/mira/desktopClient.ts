import * as v from "valibot";

// Desktop and dashboard update independently. Validate the fields we use and
// let older dashboard documents ignore capabilities added by a newer shell.
const stateSchema = v.object({
    message: v.pipe(v.string(), v.maxLength(512)),
    computerId: v.nullable(v.pipe(v.string(), v.uuid())),
    busy: v.boolean(),
    canStart: v.boolean(),
    canStop: v.boolean(),
    canUpdate: v.boolean(),
    startOnLogin: v.optional(v.boolean()),
    nativeBrowser: v.optional(v.boolean()),
    browserAttached: v.optional(v.boolean()),
});
const replySchema = v.object({
    type: v.literal("mira-desktop"),
    protocol: v.literal(1),
    id: v.pipe(v.string(), v.uuid()),
    state: stateSchema,
    error: v.nullable(v.pipe(v.string(), v.maxLength(512))),
});
export type DesktopState = v.InferOutput<typeof stateSchema>;
type DesktopRequest =
    | { readonly action: "state" | "startup" | "connect" | "stop" | "forget" | "update" }
    | { readonly action: "setStartup"; readonly enabled: boolean }
    | ({
          readonly action: "embedBrowser" | "positionBrowser";
          readonly ticket: string;
      } & NativeBrowserBounds)
    | {
          readonly action: "hideBrowser" | "allowBrowserForeground";
          readonly ticket: string;
      }
    | { readonly action: "pair"; readonly ticket: string };
export interface NativeBrowserBounds {
    readonly x: number;
    readonly y: number;
    readonly width: number;
    readonly height: number;
    readonly zoom: number;
    /** Overlapping menu edges in viewport CSS pixels, grouped as left, top, right, bottom. */
    readonly menuEdges?: readonly number[];
}
interface WebViewBridge {
    postMessage: (message: unknown) => void;
    addEventListener: (event: "message", listener: (event: MessageEvent) => void) => void;
    removeEventListener: (
        event: "message",
        listener: (event: MessageEvent) => void
    ) => void;
}
function bridge(): WebViewBridge | undefined {
    return (globalThis as typeof globalThis & { chrome?: { webview?: WebViewBridge } })
        .chrome?.webview;
}

/** Dismiss only the native child bound to this exact challenge.
 * @param id - The opaque browser confirmation ID rendered by Homelab.
 */
export function closeVerificationWindow(id: string): void {
    bridge()?.postMessage("browser-verification-closed:" + id);
}

/**
 * Detect the optional Windows shell.
 * @returns Whether the local message bridge exists; web features remain independent.
 */
export function hasDesktopBridge(): boolean {
    return typeof bridge()?.postMessage === "function";
}

/** Receive an event from the dashboard's native browser bridge.
 * @param action - Native workspace event to subscribe to.
 * @param handle - Respond in the current browser workspace.
 * @returns A subscription cleanup for this dashboard pane.
 */
export function onNativeBrowserEvent(
    action: "focusAddress" | "presentationChanged",
    handle: () => void
) {
    const host = bridge();
    const receive = (event: MessageEvent<unknown>) => {
        if (
            v.is(
                v.strictObject({
                    type: v.literal("mira-native-browser"),
                    protocol: v.literal(1),
                    action: v.literal(action),
                }),
                event.data
            )
        )
            handle();
    };
    host?.addEventListener("message", receive);
    return () => host?.removeEventListener("message", receive);
}

/** Resolve the sending PC before admitting a chat message or voice transcript.
 * @param signal - Optional cancellation while the paired desktop answers.
 * @returns No hint on the web, the paired PC ID on Windows, or an explicit unavailable hint if the lookup fails or the PC is unpaired.
 */
export async function chatMessageSource(
    signal?: AbortSignal
): Promise<{ sourceComputer?: string }> {
    signal?.throwIfAborted();
    if (!hasDesktopBridge()) return {};
    try {
        const state = await requestDesktop({ action: "state" }, signal);
        return { sourceComputer: state.computerId ?? "unavailable" };
    } catch {
        signal?.throwIfAborted();
        return { sourceComputer: "unavailable" };
    }
}

/**
 * Request one fixed Windows operation without sending account cookies or provider credentials.
 * @param input - Local connection action; pairing carries only the one-use enrollment ticket.
 * @param signal - Cancels the local wait, never retries an uncertain operation.
 * @returns An acknowledged local state, not proof that an asynchronous connection/update finished.
 */
export function requestDesktop(
    input: DesktopRequest,
    signal?: AbortSignal
): Promise<DesktopState> {
    const host = bridge();
    if (!host)
        return Promise.reject(
            new Error("Open Homelab for Windows to use local computer controls.")
        );
    const id = crypto.randomUUID();
    return new Promise((resolve, reject) => {
        const cleanup = () => {
            clearTimeout(timer);
            host.removeEventListener("message", receive);
            signal?.removeEventListener("abort", cancel);
        };
        const cancel = () => {
            cleanup();
            reject(new Error("The local request was cancelled."));
        };
        const receive = (event: MessageEvent<unknown>) => {
            const message = event.data;
            if (
                typeof message !== "object" ||
                message === null ||
                !("type" in message) ||
                message.type !== "mira-desktop" ||
                !("id" in message) ||
                message.id !== id
            )
                return;
            const result = v.safeParse(replySchema, message);
            cleanup();
            if (!result.success)
                reject(new Error("The Windows app returned an incompatible response."));
            else if (result.output.error) reject(new Error(result.output.error));
            else resolve(result.output.state);
        };
        host.addEventListener("message", receive);
        signal?.addEventListener("abort", cancel, { once: true });
        const timer = setTimeout(() => {
            cleanup();
            reject(
                new Error(
                    "Homelab for Windows did not respond. Check the app before trying again."
                )
            );
        }, 8000);
        if (signal?.aborted) {
            cancel();
            return;
        }
        try {
            host.postMessage({ type: "mira-desktop", protocol: 1, id, ...input });
        } catch {
            cleanup();
            reject(new Error("The local request could not be sent."));
        }
    });
}
