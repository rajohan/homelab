import { httpOperations } from "@homelab/contracts/generated/http";
import { Button } from "@homelab/ui";
import RFB from "@novnc/novnc";
import { Unplug } from "lucide-react";
import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

import { BrowserClipboard, type BrowserClipboardControls } from "./BrowserClipboard";
import { browserDownloadRecipient } from "./browserDownloadRecipient";

/** Attach native keyboard, touch and pointer input to the current operator control period.
 * @returns An input surface aligned to the framebuffer and the current clipboard controls.
 */
export function BrowserInputLayer({
    accessId,
    epoch,
    overlay,
    onControlsChange,
}: {
    readonly overlay: HTMLDivElement | null;
    readonly onControlsChange: (controls: BrowserClipboardControls | null) => void;
    readonly accessId: string;
    readonly epoch: string;
}) {
    const target = useRef<HTMLDivElement>(null);
    const [attempt, setAttempt] = useState(0);
    const claim = useRef(false);
    const [state, setState] = useState<
        "connecting" | "claiming" | "connected" | "disconnected"
    >("connecting");
    useEffect(() => {
        const element = target.current;
        if (!element) return;
        const url = new URL(httpOperations.browserDisplay.path, location.href);
        url.protocol = url.protocol === "https:" ? "wss:" : "ws:";
        url.searchParams.set("id", accessId);
        url.searchParams.set("epoch", epoch);
        // Only the operator's click may displace another view. Automatic
        // reconnects and background windows can only claim a free input stream.
        url.searchParams.set("input", claim.current ? "claim" : "1");
        claim.current = false;
        url.searchParams.set("recipient", browserDownloadRecipient());
        const input = new RFB(element, url.href);
        input.scaleViewport = true;
        const canvas = element.querySelector("canvas");
        if (canvas) canvas.tabIndex = 0;
        let retry: ReturnType<typeof setTimeout> | undefined;
        let online = false;
        const connected = () => {
            online = true;
            setState("connected");
        };
        const disconnected = () => {
            setState("disconnected");
            if (online && !document.hidden) {
                retry = setTimeout(() => setAttempt((value) => value + 1), 1000);
            }
            online = false;
        };
        const credentials = () => input.disconnect();
        const preserveEscape = (event: KeyboardEvent) => {
            if (event.key === "Escape") event.stopPropagation();
        };
        element.addEventListener("keydown", preserveEscape);
        input.addEventListener("connect", connected);
        input.addEventListener("disconnect", disconnected);
        input.addEventListener("credentialsrequired", credentials);
        return () => {
            clearTimeout(retry);
            element.removeEventListener("keydown", preserveEscape);
            input.removeEventListener("connect", connected);
            input.removeEventListener("disconnect", disconnected);
            input.removeEventListener("credentialsrequired", credentials);
            input.disconnect();
        };
    }, [accessId, epoch, attempt]);
    return (
        <>
            <div className="relative col-start-1 row-start-1 overflow-hidden">
                <div
                    role="application"
                    aria-label="Control remote Chromium"
                    ref={target}
                    className="absolute inset-0 opacity-0"
                />
            </div>
            {overlay &&
                createPortal(
                    <>
                        {(state === "disconnected" || state === "claiming") && (
                            <Button
                                icon={Unplug}
                                variant="secondary"
                                busy={state === "claiming"}
                                className="pointer-events-auto absolute inset-x-0 top-3 mx-auto w-fit shadow"
                                onClick={() => {
                                    claim.current = true;
                                    setState("claiming");
                                    setAttempt((value) => value + 1);
                                }}
                            >
                                Use controls here
                            </Button>
                        )}
                        {state === "connected" && (
                            <BrowserClipboard
                                accessId={accessId}
                                epoch={epoch}
                                target={target}
                                onControlsChange={onControlsChange}
                            />
                        )}
                    </>,
                    overlay
                )}
        </>
    );
}
