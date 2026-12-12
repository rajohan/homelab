import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
import { serverBrowserScreen } from "@homelab/contracts/miraBrowserViewport";
import { Button } from "@homelab/ui";
import { RefreshCw } from "lucide-react";
import { useEffect, useImperativeHandle, useRef, useState } from "react";

import { BrowserAgentPointer } from "./BrowserAgentPointer";
import type { BrowserClipboardControls } from "./BrowserClipboard";
import type { BrowserConsoleBatch } from "./browserConsole";
import { BrowserInputLayer } from "./BrowserInputLayer";
import type { PageNavigation } from "./BrowserPageActions";
import { BrowserPageDialog } from "./BrowserPageDialog";
import {
    type BrowserStreamPicture,
    type BrowserStreamStatus,
    openBrowserStream,
} from "./browserStream";
import {
    type BrowserViewControls,
    useBrowserViewControls,
} from "./useBrowserViewControls";

/** Display the selected tab of the server browser and send the operator's input to it, beside Mira's work or during a pause.
 * @returns A live, keyboard-focusable browser viewport with explicit connection recovery.
 */
export function BrowserLiveView({
    accessId,
    epoch,
    interactive,
    tabs,
    navigate,
    onControlsChange,
    onConsole,
}: {
    readonly accessId: string;
    readonly epoch: string;
    /** Keys, pointer and clipboard reach the page. */
    readonly interactive: boolean;
    readonly tabs: MiraBrowserTabs | null;
    readonly navigate: PageNavigation;
    readonly onControlsChange: (controls: BrowserViewControls | null) => void;
    /** Takes the console lines of the tab on show as the stream brings them. */
    readonly onConsole: (lines: BrowserConsoleBatch) => void;
}) {
    const canvas = useRef<HTMLCanvasElement>(null);
    const [overlay, setOverlay] = useState<HTMLDivElement | null>(null);
    const [attempt, setAttempt] = useState(0);
    const failures = useRef(0);
    const [clipboard, setClipboard] = useState<BrowserClipboardControls | null>(null);
    const [state, setState] = useState<"connecting" | "connected" | "disconnected">(
        "connecting"
    );
    const [status, setStatus] = useState<BrowserStreamStatus | null>(null);
    const [frame, setFrame] = useState<{ width: number; height: number }>(
        serverBrowserScreen
    );
    const picture = useRef<(() => Promise<ImageBitmap>) | null>(null);
    // The last picture of the stream stays on the canvas, which is copied as it is.
    useImperativeHandle(
        picture,
        () => async () => {
            if (!canvas.current) throw new Error("The browser shows no picture.");
            return createImageBitmap(canvas.current);
        },
        []
    );
    const { scale, changeZoom } = useBrowserViewControls(
        state === "connected",
        interactive ? clipboard : null,
        onControlsChange,
        picture
    );
    useEffect(() => {
        failures.current = 0;
    }, [accessId]);
    useEffect(() => {
        const target = canvas.current;
        const context = target?.getContext("2d");
        if (!target || !context) return;
        let active = true;
        let connectedAt = 0;
        let retry: ReturnType<typeof setTimeout> | undefined;
        let silent: ReturnType<typeof setTimeout> | undefined;
        let decoding = false;
        let newest: BrowserStreamPicture | null = null;
        const connected = () => {
            if (connectedAt) return;
            connectedAt = performance.now();
            clearTimeout(silent);
            setState("connected");
        };
        const draw = async (picture: BrowserStreamPicture) => {
            decoding = true;
            try {
                const bitmap = await createImageBitmap(
                    new Blob([picture.jpeg], { type: "image/jpeg" })
                );
                if (active) {
                    if (
                        target.width !== bitmap.width ||
                        target.height !== bitmap.height
                    ) {
                        target.width = bitmap.width;
                        target.height = bitmap.height;
                        setFrame({ width: bitmap.width, height: bitmap.height });
                    }
                    context.drawImage(bitmap, 0, 0);
                    connected();
                }
                bitmap.close();
            } catch {
                // A picture that cannot be decoded is skipped; the next one replaces it.
            }
            stream.drawn(picture.sequence);
            decoding = false;
            if (newest && active) {
                const next = newest;
                newest = null;
                void draw(next);
            }
        };
        const stream = openBrowserStream(
            { id: accessId },
            {
                hello: () => {
                    // A browser that greets and then shows nothing is not a live view.
                    silent = setTimeout(() => stream.close(), 10_000);
                },
                picture: (picture) => {
                    if (!active) return;
                    if (!decoding) {
                        void draw(picture);
                        return;
                    }
                    // Only the newest waits. The one it replaces still counts as received.
                    if (newest) stream.drawn(newest.sequence);
                    newest = picture;
                },
                console: (lines) => {
                    if (active) onConsole(lines);
                },
                status: (next) => {
                    if (!active) return;
                    setStatus(next);
                    // A page that waits in a dialog draws nothing until it is answered.
                    if (next.dialog) connected();
                },
                closed: () => {
                    clearTimeout(silent);
                    if (!active) return;
                    if (connectedAt && performance.now() - connectedAt > 10_000)
                        failures.current = 0;
                    connectedAt = 0;
                    if (failures.current >= 3) {
                        setState("disconnected");
                        return;
                    }
                    setState("connecting");
                    retry = setTimeout(
                        () => setAttempt((value) => value + 1),
                        500 * 2 ** failures.current
                    );
                    failures.current++;
                },
            }
        );
        return () => {
            active = false;
            clearTimeout(retry);
            clearTimeout(silent);
            stream.close();
        };
    }, [accessId, attempt, onConsole]);
    const size = status ?? frame;
    return (
        <section
            aria-label="Live Chromium browser"
            className="relative flex min-h-44 min-w-0 flex-1 flex-col"
        >
            <section
                className={`@container-size flex min-h-24 min-w-0 flex-1 flex-col overscroll-contain bg-primary-950 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400 ${scale <= 1 ? "overflow-hidden" : "overflow-auto"}`}
                aria-label="Browser viewport"
                data-browser-viewport=""
                tabIndex={interactive ? -1 : 0}
                onPointerDownCapture={(event) => {
                    if (!interactive) event.currentTarget.focus({ preventScroll: true });
                }}
                onKeyDownCapture={(event) => {
                    if (
                        state !== "connected" ||
                        (!event.ctrlKey && !event.metaKey) ||
                        event.altKey ||
                        (event.target instanceof HTMLElement &&
                            event.target.closest("button, textarea, input"))
                    )
                        return;
                    switch (event.key) {
                        case "+":
                        case "=": {
                            changeZoom("in");
                            break;
                        }
                        case "-": {
                            changeZoom("out");
                            break;
                        }
                        case "0": {
                            changeZoom("fit");
                            break;
                        }
                        default: {
                            return;
                        }
                    }
                    event.preventDefault();
                    event.stopPropagation();
                }}
            >
                <div
                    className="relative mx-auto shrink-0 overflow-hidden bg-white"
                    style={{
                        width: `min(${scale * 100}cqw, ${(scale * 100 * frame.width) / frame.height}cqh)`,
                        aspectRatio: `${frame.width} / ${frame.height}`,
                    }}
                >
                    <div className="absolute inset-0 grid grid-cols-1 grid-rows-1">
                        <canvas
                            ref={canvas}
                            aria-label="Remote Chromium window"
                            className="pointer-events-none col-start-1 row-start-1 size-full"
                        />
                        {interactive && state === "connected" && (
                            <BrowserInputLayer
                                key={epoch}
                                onControlsChange={setClipboard}
                                overlay={overlay}
                                status={status}
                                tabs={tabs}
                                navigate={navigate}
                                clipboard={clipboard}
                                accessId={accessId}
                                epoch={epoch}
                            />
                        )}
                    </div>
                    {state === "connected" && status && (
                        <BrowserAgentPointer
                            agent={status.agent}
                            width={size.width}
                            height={size.height}
                        />
                    )}
                    {state === "connected" && status?.dialog && !interactive && (
                        <BrowserPageDialog dialog={status.dialog} answer={null} />
                    )}
                    {state === "connected" && status?.shield && (
                        <output className="absolute inset-x-0 top-3 mx-auto w-fit rounded-md border border-primary-700 bg-surface-panel px-3 py-1.5 text-sm text-primary-200 shadow">
                            Mira cannot see this tab while you enter a password or code.
                        </output>
                    )}
                    {state === "connected" && status?.crashed && (
                        <output className="absolute inset-x-0 top-3 mx-auto w-fit rounded-md border border-primary-700 bg-surface-panel px-3 py-1.5 text-sm text-primary-200 shadow">
                            The page stopped. Opening it again…
                        </output>
                    )}
                    {state !== "connected" && (
                        <div className="absolute inset-0 flex flex-col items-center justify-center gap-3 bg-primary-950 p-6 text-center">
                            <output className="text-sm text-primary-200">
                                {state === "connecting"
                                    ? "Connecting to Chromium…"
                                    : "Browser display disconnected."}
                            </output>
                            {state === "disconnected" && (
                                <Button
                                    variant="secondary"
                                    onClick={() => {
                                        failures.current = 0;
                                        setState("connecting");
                                        setAttempt((value) => value + 1);
                                    }}
                                >
                                    <RefreshCw size={14} aria-hidden="true" /> Reconnect
                                    display
                                </Button>
                            )}
                        </div>
                    )}
                </div>
            </section>
            <div ref={setOverlay} className="pointer-events-none absolute inset-0" />
        </section>
    );
}
