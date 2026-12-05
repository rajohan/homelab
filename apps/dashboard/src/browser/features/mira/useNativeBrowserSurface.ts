import { checkBrowserViewerEmbedOutput } from "@homelab/contracts/generated/httpValidators";
import { type RefObject, useEffect, useImperativeHandle, useRef, useState } from "react";

import { type DesktopPageFrame, viewerRequest } from "./desktopBrowserPreview";
import { hasDesktopBridge, onNativeBrowserEvent, requestDesktop } from "./desktopClient";
import { nativeBrowserBounds, observeNativeBrowserLayout } from "./nativeBrowserLayout";

/** Mount the selected WebView on its own paired PC while the operator has control.
 * @returns The locally mounted document and a way to refresh its identity after navigation.
 */
export function useNativeBrowserSurface(
    slot: RefObject<HTMLDivElement | null>,
    enabled: boolean,
    frame: DesktopPageFrame | null,
    zoom: number,
    url: string,
    foregroundControl: RefObject<(() => Promise<void>) | null>
) {
    const [surface, setSurface] = useState<DesktopPageFrame | null>(null);
    const [detached, setDetached] = useState(false);
    const takeSurface = useRef<() => void>(null);
    const allowForeground = useRef<(() => Promise<void>) | null>(null);
    useImperativeHandle(
        foregroundControl,
        () => async () => {
            await allowForeground.current?.();
        },
        []
    );
    const page = useRef(frame);
    const scale = useRef(zoom);
    const position = useRef<() => void>(null);
    const renew = useRef<() => void>(null);
    useEffect(() => {
        page.current = frame;
    }, [frame]);
    useEffect(() => {
        scale.current = zoom;
        position.current?.();
    }, [zoom]);
    const eligible = enabled && !!frame && hasDesktopBridge();
    useEffect(() => {
        const element = slot.current;
        if (!eligible || !element) return;
        const lifetime = new AbortController();
        const { signal } = lifetime;
        let ticket: string | undefined;
        let computerId: string | null = null;
        let timer: ReturnType<typeof setTimeout>;
        let current: DesktopPageFrame | null = null;
        let lastBounds = "";
        let stopLayout: (() => void) | undefined;
        let acquiring = false;
        let refreshRequested = false;
        let takeRequested = false;
        let positioning = false;
        let dirty = false;
        const release = () => {
            stopLayout?.();
            stopLayout = undefined;
            const old = ticket;
            ticket = undefined;
            current = null;
            lastBounds = "";
            if (!signal.aborted) setSurface(null);
            if (old)
                void requestDesktop({ action: "hideBrowser", ticket: old }).catch(
                    () => {}
                );
        };
        const layout = async () => {
            dirty = true;
            if (positioning || !ticket || !current) return;
            const owner = ticket;
            positioning = true;
            try {
                while (dirty && owner === ticket && !signal.aborted) {
                    dirty = false;
                    const bounds = nativeBrowserBounds(element, scale.current);
                    const key = JSON.stringify(bounds);
                    if (lastBounds !== key) {
                        const receipt = await requestDesktop(
                            { action: "positionBrowser", ticket: owner, ...bounds },
                            signal
                        );
                        if (!receipt.browserAttached)
                            throw new Error("Surface detached.");
                        if (ticket !== owner || signal.aborted) return;
                        lastBounds = key;
                    }
                    // A dialog can cover the slot without releasing the renderer. Keep its
                    // document identity and suspend streamed input until the ticket ends.
                    setSurface(current);
                }
            } catch {
                if (owner === ticket) release();
            } finally {
                positioning = false;
            }
        };
        const refresh = async () => {
            if (signal.aborted) return;
            if (acquiring) {
                refreshRequested = true;
                return;
            }
            acquiring = true;
            refreshRequested = false;
            const takeover = takeRequested;
            takeRequested = false;
            clearTimeout(timer);
            try {
                const observed = current ?? page.current;
                if (!observed || document.hidden) {
                    release();
                    return;
                }
                if (!computerId) {
                    const device = await requestDesktop({ action: "state" }, signal);
                    if (!device.nativeBrowser || !device.computerId) return;
                    computerId = device.computerId;
                }
                const response = await viewerRequest(
                    url,
                    {
                        kind: "embed",
                        computerId,
                        ...(ticket ? { ticket } : {}),
                        ...(takeover ? { takeover: true } : {}),
                        tabId: observed.tabId,
                        documentId: observed.documentId,
                    },
                    signal
                );
                if (!response.ok) throw new Error("Local presentation unavailable.");
                const offer: unknown = await response.json();
                if (!checkBrowserViewerEmbedOutput(offer))
                    throw new Error("Invalid browser surface.");
                signal.throwIfAborted();
                setDetached(offer.presentation === "detached");
                if (offer.presentation === "detached") {
                    release();
                    return;
                }
                if (!ticket) {
                    ticket = offer.ticket;
                    const bounds = nativeBrowserBounds(element, scale.current);
                    const receipt = await requestDesktop(
                        { action: "embedBrowser", ticket, ...bounds },
                        signal
                    );
                    if (!receipt.browserAttached)
                        throw new Error("Local browser did not attach.");
                    lastBounds = JSON.stringify(bounds);
                    stopLayout = observeNativeBrowserLayout(element, () => void layout());
                    // Claiming the panel fences the pre-claim frame. Read the mounted
                    // document from the ticket before exposing it to window commands.
                    refreshRequested = true;
                    return;
                } else if (offer.ticket !== ticket || offer.presentation !== "embedded") {
                    throw new Error("Local presentation changed.");
                }
                if (
                    !current ||
                    current.tabId !== offer.tabId ||
                    current.documentId !== offer.documentId
                )
                    current = {
                        ...observed,
                        tabId: offer.tabId,
                        documentId: offer.documentId,
                    };
                await layout();
            } catch {
                if (!signal.aborted) setDetached(false);
                release();
            } finally {
                acquiring = false;
                if (!signal.aborted)
                    timer = setTimeout(
                        () => void refresh(),
                        refreshRequested || takeRequested ? 0 : 3000
                    );
            }
        };
        position.current = () => void layout();
        allowForeground.current = async () => {
            if (ticket && !signal.aborted)
                await requestDesktop(
                    { action: "allowBrowserForeground", ticket },
                    signal
                ).catch(() => {});
        };
        renew.current = () => void refresh();
        takeSurface.current = () => {
            takeRequested = true;
            void refresh();
        };
        const unsubscribe = onNativeBrowserEvent(
            "presentationChanged",
            () => void refresh()
        );
        const leave = () => release();
        window.addEventListener("pagehide", leave);
        void refresh();
        return () => {
            lifetime.abort();
            clearTimeout(timer);
            unsubscribe();
            takeSurface.current = null;
            allowForeground.current = null;
            window.removeEventListener("pagehide", leave);
            position.current = null;
            renew.current = null;
            release();
            setSurface(null);
            setDetached(false);
        };
    }, [eligible, slot, url]);
    return { surface, renew, detached, takeSurface };
}
