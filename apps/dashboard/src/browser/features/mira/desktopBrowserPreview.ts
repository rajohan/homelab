import { httpOperations } from "@homelab/contracts/generated/http";
import {
    browserViewerClipboard,
    browserViewerConsole,
    browserViewerContext,
    browserViewerDevtools,
    browserViewerEmbed,
    browserViewerForeground,
    browserViewerInput,
    browserViewerPreview,
    browserViewerViewport,
} from "@homelab/contracts/generated/httpValidators";
import type { DesktopBrowserViewerRequest } from "@homelab/contracts/miraDesktopBrowserView";

import type { useIdentityClient } from "../../identity/IdentityClientContext";

const frameHeaders = httpOperations.browserViewerPreview.frameHeaders;
const operations = {
    preview: browserViewerPreview,
    viewport: browserViewerViewport,
    embed: browserViewerEmbed,
    context: browserViewerContext,
    clipboard: browserViewerClipboard,
    console: browserViewerConsole,
    foreground: browserViewerForeground,
    devtools: browserViewerDevtools,
    input: browserViewerInput,
} as const;

/** Send a same-origin operator request for one browser grant and control generation.
 * @param url - Session-scoped dashboard endpoint.
 * @param request - One validated viewer operation.
 * @param signal - Current session or gesture lifetime.
 * @returns The authenticated, non-cacheable response from the paired PC.
 */
export function viewerRequest(
    url: string,
    request: DesktopBrowserViewerRequest,
    signal?: AbortSignal
) {
    const operation = operations[request.kind];
    if (!operation.checkInput(request))
        throw new Error("Invalid browser viewer request.");
    // The host allows 18 seconds for the companion, including its connection handshake.
    const timeout = AbortSignal.timeout(30_000);
    return fetch(url, {
        method: httpOperations[operation.name].method,
        credentials: "same-origin",
        cache: "no-store",
        headers: { "Content-Type": "application/json", "X-Homelab-Passive": "1" },
        body: JSON.stringify(request),
        signal: signal ? AbortSignal.any([signal, timeout]) : timeout,
    });
}

export interface DesktopPage {
    documentId: string;
    tabId: string;
}
export interface DesktopPageFrame extends DesktopPage {
    width: number;
    height: number;
}

/** Paint only changed pages and keep a single preview request in flight.
 * @param canvas - Canvas owned by the current viewer and control generation.
 * @param request - Fetch a checked frame, or a receipt if the canvas is current.
 * @param report - Set the displayed page identity and local security prompt state.
 * @param pointed - Set where Mira last acted, as fractions of the page, or null when the tab shown has no such point.
 * @param signal - Abort when the viewer leaves this browser session.
 * @returns On-demand refresh and an input path that paints the result of the same host operation.
 */
export function watchDesktopBrowserPreview(
    canvas: HTMLCanvasElement,
    request: (previousFrame: string | null) => Promise<Response>,
    report: (
        page: DesktopPage | null,
        frame: DesktopPageFrame | null,
        prompt: boolean,
        disconnected: boolean
    ) => void,
    pointed: (agent: { x: number; y: number; serial: number } | null) => void,
    signal: AbortSignal
) {
    const context = canvas.getContext("2d", { alpha: false });
    if (!context) throw new Error("Canvas is unavailable.");
    let frame: DesktopPageFrame | null = null;
    let token: string | null = null;
    let timer: ReturnType<typeof setTimeout> | undefined;
    let fetching = false;
    let resized: (() => void) | undefined;
    function settleResize() {
        resized?.();
        resized = undefined;
    }
    let generation = 0;
    let activeUntil = 0;
    let interactingUntil = 0;
    let pendingCaptures = 0;
    let lastRequest = Number.NEGATIVE_INFINITY;
    const interval = (now: number) => {
        // A 202 starts an asynchronous WebView capture. Collect it promptly even
        // on an idle page, then back off if the next document is still loading.
        if (pendingCaptures === 1) return 33;
        if (pendingCaptures > 1) return 220;
        if (now < interactingUntil) return 33;
        if (now < activeUntil) return 80;
        return token ? 500 : 220;
    };
    const clear = (disconnected: boolean) => {
        token = null;
        frame = null;
        pendingCaptures = 0;
        context.clearRect(0, 0, canvas.width, canvas.height);
        report(null, null, false, disconnected);
    };
    const paint = async (response: Response, current: number) => {
        if (current !== generation || signal.aborted) return;
        if (!response.ok) throw new Error("Browser display disconnected.");
        const documentId = response.headers.get(frameHeaders.document);
        const tabId = response.headers.get(frameHeaders.tab);
        const nextToken = response.headers.get(frameHeaders.frame);
        if (!documentId || !tabId) throw new Error("Missing browser frame identity.");
        if (response.status !== 202) pendingCaptures = 0;
        if (response.status === 202) {
            if (frame && (frame.documentId !== documentId || frame.tabId !== tabId))
                clear(false);
            pendingCaptures++;
        } else if (response.status === 204) {
            if (
                !token ||
                token !== nextToken ||
                frame?.tabId !== tabId ||
                frame.documentId !== documentId
            )
                throw new Error("The canvas needs a fresh frame.");
        } else {
            const image = await createImageBitmap(await response.blob());
            try {
                if (current !== generation || signal.aborted) return;
                const { width, height } = image;
                if (canvas.width !== width) canvas.width = width;
                if (canvas.height !== height) canvas.height = height;
                context.drawImage(image, 0, 0);
                if (
                    frame?.documentId !== documentId ||
                    frame.tabId !== tabId ||
                    frame.width !== width ||
                    frame.height !== height
                )
                    frame = { documentId, tabId, width, height };
                token = nextToken;
                if (token) activeUntil = performance.now() + 650;
            } finally {
                image.close();
            }
        }
        const parts = (response.headers.get(frameHeaders.agent) ?? "").split(",");
        const agent = {
            x: Number(parts[0]),
            y: Number(parts[1]),
            serial: Number(parts[2]),
        };
        const known =
            parts.length === 3 &&
            Number.isFinite(agent.x) &&
            Number.isFinite(agent.y) &&
            Number.isFinite(agent.serial);
        // A picture without the point belongs to a tab Mira did not just act in. A reply
        // that only asks to wait says nothing about it.
        if (known) pointed(agent);
        else if (response.status !== 202) pointed(null);
        if (response.status !== 202 || pendingCaptures >= 3) settleResize();
        report(
            response.status === 202 && !token && frame ? null : { tabId, documentId },
            frame,
            response.headers.get(frameHeaders.security) === "pending",
            false
        );
    };
    let inputPending = false;
    const schedule = (wait: number) => {
        clearTimeout(timer);
        if (!document.hidden && !signal.aborted && !fetching && !inputPending)
            timer = setTimeout(() => void capture(), Math.max(0, wait));
    };
    const capture = async () => {
        if (document.hidden || fetching || inputPending || signal.aborted) return;
        fetching = true;
        const current = generation;
        lastRequest = performance.now();
        let retry = false;
        let response: Response | undefined;
        try {
            response = await request(token);
            await paint(response, current);
        } catch {
            if (!signal.aborted && current === generation) {
                if (!response || [502, 503, 504].includes(response.status)) {
                    // Preserve the current canvas through transport outages. A fresh capture
                    // must confirm the document before the operator can send input again.
                    token = null;
                    pendingCaptures = 0;
                    report(null, frame, false, true);
                } else {
                    clear(true);
                }
                settleResize();
                retry = true;
            }
        } finally {
            fetching = false;
            const now = performance.now();
            schedule(retry ? 2000 : lastRequest + interval(now) - now);
        }
    };
    const wake = () => {
        const now = performance.now();
        interactingUntil = now + 250;
        schedule(lastRequest + interval(now) - now);
    };
    const input = async (submit: (previousFrame: string | null) => Promise<Response>) => {
        signal.throwIfAborted();
        clearTimeout(timer);
        // An idle capture may already be on its way back. Only the newer input result can paint.
        const current = ++generation;
        inputPending = true;
        lastRequest = performance.now();
        try {
            const response = await submit(token);
            if (!response.ok) throw new Error("Browser input did not complete.");
            if (response.headers.has(frameHeaders.document)) {
                await paint(response, current);
            }
        } finally {
            inputPending = false;
            wake();
        }
    };
    document.addEventListener(
        "visibilitychange",
        () => {
            generation++;
            clearTimeout(timer);
            if (document.hidden) {
                settleResize();
                clear(false);
            } else wake();
        },
        { signal }
    );
    signal.addEventListener(
        "abort",
        () => {
            clearTimeout(timer);
            settleResize();
            context.clearRect(0, 0, canvas.width, canvas.height);
        },
        { once: true }
    );
    void capture();
    const resync = () => {
        generation++;
        token = null;
        schedule(0);
    };
    // A resize rotates the document grant. Wait for the new preview before
    // issuing another request so the next drag sample cannot use stale coordinates.
    function afterResize() {
        if (signal.aborted || document.hidden) return;
        settleResize();
        resync();
        return new Promise<void>((resolve) => {
            resized = resolve;
        });
    }
    canvas.addEventListener("contextrestored", resync, { signal });
    return { wake, input, resync, afterResize };
}

/** Send an operator request that changes the browser, asking for the sign-in to be
 * verified anew when the server requires it.
 * @param identity - The dashboard's sign-in, which shows the verification.
 * @param url - Session-scoped dashboard endpoint.
 * @param request - One validated viewer operation.
 * @param signal - Current session or gesture lifetime.
 * @returns The response, after verification where it was asked for.
 */
export function verifiedViewerRequest(
    identity: ReturnType<typeof useIdentityClient>,
    url: string,
    request: DesktopBrowserViewerRequest,
    signal?: AbortSignal
) {
    return identity.verifiedOperation(
        async (active) => {
            const response = await viewerRequest(
                url,
                request,
                signal ? AbortSignal.any([active, signal]) : active
            );
            if (response.status === 412) throw new Error("STEP_UP_REQUIRED");
            return response;
        },
        (error) => error instanceof Error && error.message === "STEP_UP_REQUIRED",
        signal
    );
}
