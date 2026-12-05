import type { HttpContracts } from "@homelab/contracts/generated/http";
import {
    checkDesktopBrowserEventOutput,
    checkDesktopRequestInput,
    checkDesktopRequestOutput,
    checkDesktopVerificationInput,
} from "@homelab/contracts/generated/httpValidators";

type DesktopPacket = HttpContracts["desktopRequest"]["input"];
type WithoutEnvelope<T> = T extends unknown ? Omit<T, "type" | "protocol" | "id"> : never;
type DesktopRequest = WithoutEnvelope<DesktopPacket>;
export type DesktopState = HttpContracts["desktopRequest"]["output"]["state"];
type Embed = Extract<DesktopRequest, { action: "embedBrowser" }>;
export type NativeBrowserBounds = Pick<
    Embed,
    "x" | "y" | "width" | "height" | "menuEdges"
> & { readonly zoom: number };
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
    const message = "browser-verification-closed:" + id;
    if (checkDesktopVerificationInput(message)) bridge()?.postMessage(message);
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
        if (checkDesktopBrowserEventOutput(event.data) && event.data.action === action)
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
            const valid = checkDesktopRequestOutput(message);
            cleanup();
            if (!valid)
                reject(new Error("The Windows app returned an incompatible response."));
            else if (message.error) reject(new Error(message.error));
            else resolve(message.state);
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
            const packet = { type: "mira-desktop", protocol: 1, id, ...input };
            if (!checkDesktopRequestInput(packet))
                throw new Error("Invalid desktop request.");
            host.postMessage(packet);
        } catch {
            cleanup();
            reject(new Error("The local request could not be sent."));
        }
    });
}
