import { httpOperations } from "@homelab/contracts/generated/http";
import {
    checkBrowserCursorOutput,
    checkBrowserViewerDevtoolsOutput,
    checkBrowserViewerForegroundOutput,
    checkBrowserViewerViewportOutput,
} from "@homelab/contracts/generated/httpValidators";
import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
import type { DesktopBrowserWindowAction } from "@homelab/contracts/miraDesktopBrowserView";
import { Button, ErrorNotice, IconButton } from "@homelab/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Keyboard, KeyRound, Monitor, RotateCw } from "lucide-react";
import {
    Fragment,
    type RefObject,
    useEffect,
    useImperativeHandle,
    useRef,
    useState,
} from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import { BrowserAgentPointer } from "./BrowserAgentPointer";
import { BrowserClipboard, type BrowserClipboardControls } from "./BrowserClipboard";
import { browserDownloadRecipient } from "./browserDownloadRecipient";
import type { PageNavigation } from "./BrowserPageActions";
import { BrowserPageContextMenu } from "./BrowserPageContextMenu";
import type { ResizeWindowsViewport } from "./BrowserViewportControls";
import { attachDesktopBrowserInput } from "./desktopBrowserInput";
import { desktopBrowserInputQueue } from "./desktopBrowserInputQueue";
import {
    type DesktopPage,
    type DesktopPageFrame,
    viewerRequest,
    watchDesktopBrowserPreview,
} from "./desktopBrowserPreview";
import {
    type BrowserViewControls,
    useBrowserViewControls,
} from "./useBrowserViewControls";
import { useNativeBrowserSurface } from "./useNativeBrowserSurface";

const zoomKeys = new Map<string, "in" | "out" | "fit">([
    ["+", "in"],
    ["=", "in"],
    ["-", "out"],
    ["0", "fit"],
]);

/** Show only the selected local browser page to the current chat operator.
 * @returns A zoomable Windows viewport with input restricted to the displayed document.
 */
export function DesktopBrowserLiveView({
    accessId,
    epoch,
    control,
    onControlsChange,
    onPresentationChange,
    resizeViewport,
    tabs,
    navigate,
}: {
    readonly accessId: string;
    readonly epoch: string;
    readonly control: boolean;
    readonly onControlsChange: (controls: BrowserViewControls | null) => void;
    readonly onPresentationChange: (native: boolean) => void;
    readonly resizeViewport: RefObject<ResizeWindowsViewport | null>;
    readonly tabs: MiraBrowserTabs | null;
    readonly navigate: PageNavigation;
}) {
    const queries = useQueryClient();
    const identity = useIdentityClient();
    const viewport = useRef<HTMLDivElement>(null);
    const canvas = useRef<HTMLCanvasElement>(null);
    const keyboard = useRef<HTMLTextAreaElement>(null);
    const [streamFrame, setStreamFrame] = useState<DesktopPageFrame | null>(null);
    const [observed, setObserved] = useState<DesktopPage | null>(null);
    const [disconnected, setDisconnected] = useState(false);
    const [attempt, setAttempt] = useState(0);
    const [inputReady, setInputReady] = useState(false);
    const [clipboard, setClipboard] = useState<BrowserClipboardControls | null>(null);
    const url =
        httpOperations.browserViewerPreview.path +
        "?" +
        new URLSearchParams({ id: accessId, epoch }).toString();
    const openWindow = useRef<
        ((action: DesktopBrowserWindowAction) => Promise<void>) | null
    >(null);
    const wakePreview = useRef<(() => void) | null>(null);
    const allowForeground = useRef<(() => Promise<void>) | null>(null);
    const display = useRef<ReturnType<typeof watchDesktopBrowserPreview> | null>(null);
    const picture = useRef<(() => Promise<ImageBitmap>) | null>(null);
    const { scale, changeZoom } = useBrowserViewControls(
        !!observed,
        control ? clipboard : null,
        onControlsChange,
        picture,
        control ? openWindow : null,
        wakePreview,
        allowForeground
    );
    const { surface, renew, detached, takeSurface } = useNativeBrowserSurface(
        viewport,
        control,
        observed,
        scale,
        url,
        allowForeground
    );
    const native = !!surface;
    useEffect(() => {
        onPresentationChange(native);
        return () => onPresentationChange(false);
    }, [native, onPresentationChange]);
    const frame = surface ?? observed;
    useImperativeHandle(
        resizeViewport,
        () => async (tabId, viewport) => {
            if (!control || !frame || frame.tabId !== tabId)
                throw new Error("The selected browser tab changed.");
            const response = await viewerRequest(url, {
                kind: "viewport",
                tabId,
                documentId: frame.documentId,
                ...(native && { presentation: "native" as const }),
                viewport,
            });
            if (!response.ok) throw new Error("The paired PC could not resize this tab.");
            if (!checkBrowserViewerViewportOutput(await response.json()))
                throw new Error("Invalid browser viewport.");
            if (native) wakePreview.current?.();
            else await display.current?.afterResize();
        },
        [control, frame, native, url]
    );
    useImperativeHandle(
        picture,
        () => async () => {
            if (!native) {
                if (!canvas.current || !streamFrame)
                    throw new Error("The browser shows no picture.");
                return createImageBitmap(canvas.current);
            }
            // The page shown in its own window is not drawn here, so one preview of it
            // is asked for. A capture that has only begun is collected a moment later.
            for (let attempt = 0; attempt < 20; attempt++) {
                const response = await viewerRequest(url, {
                    kind: "preview",
                    previousFrame: null,
                });
                if (response.status === 200)
                    return createImageBitmap(await response.blob());
                if (response.status !== 202) break;
                await new Promise((resolve) => setTimeout(resolve, 150));
            }
            throw new Error("The browser shows no picture.");
        },
        [native, streamFrame, url]
    );
    const [windowError, setWindowError] = useState<{
        documentId: string;
        error: Error;
    } | null>(null);
    const [securityPrompt, setSecurityPrompt] = useState(false);
    const [agent, setAgent] = useState<{ x: number; y: number; serial: number } | null>(
        null
    );
    const [backgroundDocument, setBackgroundDocument] = useState<string | null>(null);
    useEffect(() => {
        if (!backgroundDocument) return;
        const timer = setTimeout(() => setBackgroundDocument(null), 15_000);
        return () => clearTimeout(timer);
    }, [backgroundDocument]);
    useEffect(() => {
        if (!control || !frame) return;
        const lifetime = new AbortController();
        let pending = false;
        openWindow.current = async (kind) => {
            if (pending) return;
            pending = true;
            setWindowError(null);
            setBackgroundDocument(null);
            try {
                const request = {
                    kind,
                    tabId: frame.tabId,
                    documentId: frame.documentId,
                };
                if (kind === "foreground") await allowForeground.current?.();
                const response =
                    kind === "foreground"
                        ? await identity.verifiedOperation(
                              async (signal) => {
                                  const result = await viewerRequest(
                                      url,
                                      request,
                                      AbortSignal.any([signal, lifetime.signal])
                                  );
                                  if (result.status === 412)
                                      throw new Error("STEP_UP_REQUIRED");
                                  return result;
                              },
                              (error) =>
                                  error instanceof Error &&
                                  error.message === "STEP_UP_REQUIRED",
                              lifetime.signal
                          )
                        : await viewerRequest(url, request, lifetime.signal);
                if (kind === "foreground" && response.status === 202) {
                    const challenge: unknown = await response.json();
                    if (
                        !checkBrowserViewerForegroundOutput(challenge) ||
                        !("status" in challenge)
                    )
                        throw new Error("Invalid browser verification response.");
                    void queries.invalidateQueries({
                        queryKey: ["operations", "mira", "browser-console"],
                    });
                    return;
                }
                if (!response.ok) throw new Error("The browser could not be opened.");
                const result: unknown = await response.json();
                if (!checkBrowserViewerDevtoolsOutput(result))
                    throw new Error("Invalid browser window response.");
                if (kind === "foreground") {
                    if (!lifetime.signal.aborted && result.focused === false)
                        setBackgroundDocument(frame.documentId);
                    renew.current?.();
                }
            } catch {
                if (!lifetime.signal.aborted) {
                    const target =
                        kind === "foreground" ? "the browser window" : "developer tools";
                    setWindowError({
                        documentId: frame.documentId,
                        error: new Error(
                            `Couldn’t open ${target} on the paired PC. Check the connection and try again.`
                        ),
                    });
                }
            } finally {
                pending = false;
            }
        };
        return () => {
            lifetime.abort();
            openWindow.current = null;
        };
    }, [control, frame, queries, url, renew, allowForeground, identity]);
    useEffect(() => {
        if (native) {
            wakePreview.current = () => renew.current?.();

            return () => {
                wakePreview.current = null;
            };
        }
        if (!canvas.current) return;
        const lifetime = new AbortController();
        display.current = watchDesktopBrowserPreview(
            canvas.current,
            (previousFrame) =>
                viewerRequest(url, { kind: "preview", previousFrame }, lifetime.signal),
            (page, painted, prompt, disconnected) => {
                setObserved((prior) =>
                    prior?.tabId === page?.tabId && prior?.documentId === page?.documentId
                        ? prior
                        : page
                );
                setStreamFrame(painted);
                setInputReady(!!page && !!painted && !disconnected);
                setSecurityPrompt(prompt);
                setDisconnected(disconnected);
            },
            (next) =>
                setAgent((prior) => (prior?.serial === next?.serial ? prior : next)),
            lifetime.signal
        );
        wakePreview.current = display.current.wake;
        return () => {
            lifetime.abort();
            display.current = null;
            wakePreview.current = null;
        };
    }, [url, attempt, native, renew]);

    useEffect(() => {
        const field = keyboard.current,
            element = canvas.current;
        if (native || !control || !inputReady || !frame || !field || !element) return;
        const lifetime = new AbortController();
        const current = display.current;
        if (!current) return;
        const send = desktopBrowserInputQueue(
            async (input) => {
                const request = (preview?: { previousFrame: string | null }) =>
                    viewerRequest(url, {
                        kind: "input",
                        recipient: browserDownloadRecipient(),
                        documentId: frame.documentId,
                        tabId: frame.tabId,
                        input,
                        ...(preview ? { preview } : {}),
                    });
                if (
                    input.action === "pointer_cancel" ||
                    input.action === "move" ||
                    input.action === "pointer_move" ||
                    (input.action === "pointer_down" && input.clickCount === 1)
                ) {
                    // Let a following drag or click reach the page before capturing its result.
                    const response = await request();
                    if (!response.ok) throw new Error("Browser input did not complete.");
                    if (input.action === "move") {
                        const cursor = response.headers.get(
                            httpOperations.browserCursor.header
                        );
                        setCursor(
                            input,
                            checkBrowserCursorOutput(cursor) ? cursor : "default"
                        );
                    }
                    if (input.action !== "pointer_cancel") current.wake();
                } else {
                    await current.input((previousFrame) => request({ previousFrame }));
                }
            },
            () => {
                setInputReady(false);
                current.resync();
            },
            lifetime.signal
        );
        const setCursor = attachDesktopBrowserInput(
            element,
            field,
            send,
            lifetime.signal
        );
        return () => {
            lifetime.abort();
            field.value = "";
        };
    }, [control, frame, url, native, inputReady]);
    const ratio = streamFrame ? streamFrame.width / streamFrame.height : 1.6;
    return (
        <section
            aria-label="Windows browser"
            className="relative flex min-h-44 min-w-0 flex-1 flex-col"
        >
            {control && frame && windowError?.documentId === frame.documentId && (
                <ErrorNotice error={windowError.error} />
            )}
            {control && detached && (
                <div className="flex items-center justify-between gap-2 border-b border-primary-700 bg-surface-panel px-3 py-1 text-xs text-primary-200">
                    <span>Open in the separate browser window</span>
                    <Button
                        icon={Monitor}
                        size="sm"
                        variant="secondary"
                        onClick={() => takeSurface.current?.()}
                    >
                        Use browser here
                    </Button>
                </div>
            )}
            {control &&
                frame &&
                ((!native && securityPrompt) ||
                    backgroundDocument === frame.documentId) && (
                    <output className="flex items-center gap-2 border-b border-primary-700 bg-surface-panel px-3 py-2 text-xs text-primary-200">
                        <KeyRound size={15} aria-hidden="true" className="shrink-0" />
                        {!native && securityPrompt
                            ? "Windows Security is waiting on your paired PC. Use Alt+Tab to switch to it."
                            : "The browser is open on your paired PC. Select Homelab browser on the Windows taskbar."}
                    </output>
                )}
            <div
                data-mira-native-browser-surface=""
                data-browser-viewport=""
                className={`@container-size relative min-h-24 min-w-0 flex-1 overscroll-contain bg-primary-950 ${native || scale <= 1 ? "overflow-hidden" : "overflow-auto"}`}
                ref={viewport}
                onKeyDownCapture={(event) => {
                    if ((!event.ctrlKey && !event.metaKey) || event.altKey) return;
                    const zoom = zoomKeys.get(event.key);
                    if (!zoom) return;
                    event.preventDefault();
                    event.stopPropagation();
                    changeZoom(zoom);
                }}
            >
                <div
                    className={`relative mx-auto ${native ? "hidden" : "block"}`}
                    style={{ width: `min(${scale * 100}cqw, ${scale * 100 * ratio}cqh)` }}
                >
                    <canvas
                        ref={canvas}
                        onPointerMove={
                            disconnected ? () => wakePreview.current?.() : undefined
                        }
                        onFocus={disconnected ? () => wakePreview.current?.() : undefined}
                        tabIndex={0}
                        aria-label={
                            control
                                ? "Control the Windows browser page"
                                : "Windows browser page"
                        }
                        className={`block w-full max-w-none focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 ${control ? "touch-none" : ""}`}
                    />
                    {streamFrame && !disconnected && (
                        <BrowserAgentPointer agent={agent} width={1} height={1} />
                    )}
                </div>
                {control && streamFrame && !native && (
                    <textarea
                        ref={keyboard}
                        aria-label="Type in the browser page"
                        tabIndex={-1}
                        className="sr-only text-base"
                        autoCapitalize="none"
                        autoComplete="off"
                        autoCorrect="off"
                        spellCheck={false}
                    />
                )}
                {!native && !streamFrame && (
                    <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-primary-950 p-4 text-center text-sm text-primary-200">
                        <output>
                            {disconnected
                                ? "Windows browser display disconnected."
                                : "Connecting to your Windows browser…"}
                        </output>
                        {disconnected && (
                            <Button
                                icon={RotateCw}
                                variant="secondary"
                                onClick={() => {
                                    setDisconnected(false);
                                    setAttempt((value) => value + 1);
                                }}
                            >
                                Reconnect display
                            </Button>
                        )}
                    </div>
                )}
            </div>
            {control && frame && (native || streamFrame) && (
                <Fragment key={frame.documentId}>
                    {!native && inputReady && streamFrame && (
                        <BrowserPageContextMenu
                            frame={streamFrame}
                            canvas={canvas}
                            url={url}
                            tabs={tabs}
                            navigate={navigate}
                            clipboard={clipboard}
                            inspect={() => void openWindow.current?.("devtools")}
                        />
                    )}
                    {!native && (
                        <IconButton
                            size="sm"
                            icon={Keyboard}
                            label="Show keyboard"
                            className="absolute right-2 bottom-2 hidden bg-surface-panel shadow pointer-coarse:inline-flex"
                            onClick={() =>
                                keyboard.current?.focus({ preventScroll: true })
                            }
                        />
                    )}
                    <BrowserClipboard
                        displayedPage={frame}
                        accessId={accessId}
                        epoch={epoch}
                        target={canvas}
                        onControlsChange={setClipboard}
                    />
                </Fragment>
            )}
        </section>
    );
}
