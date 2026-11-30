import {
    type BrowserViewport,
    browserViewportLimit,
} from "@homelab/contracts/miraBrowserViewport";
import { ErrorNotice } from "@homelab/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import {
    type RefObject,
    useEffect,
    useEffectEvent,
    useImperativeHandle,
    useRef,
} from "react";

import { BrowserViewportToolbar } from "./BrowserViewportToolbar";

export type ResizeWindowsViewport = (
    tabId: string,
    next: BrowserViewport
) => Promise<void>;

/** Apply operator-selected viewport sizes and fit the stream after a deliberate pane resize.
 * @returns The optional responsive toolbar and any Windows command error.
 */
export function BrowserViewportControls({
    active,
    control,
    disabled,
    current,
    tabId,
    accessId,
    windows,
    direct,
    pane,
    resizeWindows,
    resizeServer,
    fitOnResize,
    close,
}: {
    readonly active: boolean;
    readonly control: boolean;
    readonly disabled: boolean;
    readonly current: BrowserViewport;
    readonly tabId: string;
    readonly accessId: string;
    readonly windows: boolean;
    readonly direct: boolean;
    readonly pane: RefObject<HTMLElement | null>;
    readonly resizeWindows: RefObject<ResizeWindowsViewport | null>;
    readonly resizeServer: (value: BrowserViewport) => void;
    readonly fitOnResize: RefObject<(() => void) | null>;
    readonly close: () => void;
}) {
    const queries = useQueryClient();
    const pendingFit = useRef<{ tabId: string; direct: boolean } | null>(null);
    const change = useMutation({
        mutationFn: (send: () => Promise<void>) => send(),
        retry: false,
        onSuccess: () =>
            queries.invalidateQueries({
                queryKey: ["operations", "mira", "browser-console", accessId],
            }),
    });
    const busy = !control || disabled || change.isPending;
    function apply(size: BrowserViewport) {
        if (busy) return;
        if (windows) {
            // Bind the gesture to the document visible when the operator committed it.
            const target = resizeWindows.current;
            change.mutate(async () => {
                if (!target)
                    throw new Error("Wait for the selected browser tab to connect.");
                await target(tabId, size);
            });
        } else resizeServer(size);
    }
    function match(claim = false) {
        const element = pane.current?.querySelector<HTMLElement>(
            "[data-browser-viewport]"
        );
        if (!element || !element.clientWidth || !element.clientHeight) return;
        const width = Math.max(
            browserViewportLimit.minWidth,
            Math.min(browserViewportLimit.maxWidth, element.clientWidth)
        );
        const height = Math.max(
            browserViewportLimit.minHeight,
            Math.min(
                browserViewportLimit.maxHeight,
                Math.floor(browserViewportLimit.pixels / width),
                element.clientHeight
            )
        );
        if (
            claim ||
            current.mode !== "panel" ||
            current.width !== width ||
            current.height !== height
        )
            apply({ mode: "panel", width, height });
    }
    function followPanel(explicit: boolean) {
        if (!control) return;
        if (current.mode !== "panel" && current.mode !== "auto") return;
        // Native geometry follows the window. A deliberate divider drag can take layout
        // control back from another viewer even if its last reported dimensions match.
        if (direct && (!explicit || current.mode === "auto")) return;
        if (busy) pendingFit.current = { tabId, direct };
        else match(explicit);
    }
    useImperativeHandle(fitOnResize, () => () => followPanel(true));
    const flushFit = useEffectEvent(() => {
        const request = pendingFit.current;
        pendingFit.current = null;
        if (
            request?.tabId === tabId &&
            request.direct === direct &&
            !document.hidden &&
            document.hasFocus()
        )
            followPanel(true);
    });
    useEffect(() => {
        // eslint-disable-next-line react-you-might-not-need-an-effect/no-event-handler -- An in-flight device command can outlast the drag. Synchronize its final size when the remote host is ready.
        if (!busy) flushFit();
    }, [busy]);
    const windowResized = useEffectEvent(() => {
        if (!document.hidden && document.hasFocus()) followPanel(false);
    });
    useEffect(() => {
        let timer: ReturnType<typeof setTimeout>;
        const schedule = () => {
            clearTimeout(timer);
            if (!document.hidden && document.hasFocus())
                timer = setTimeout(windowResized, 250);
        };
        window.addEventListener("resize", schedule);
        const cancel = () => {
            clearTimeout(timer);
            pendingFit.current = null;
        };
        window.addEventListener("blur", cancel);
        return () => {
            cancel();
            window.removeEventListener("resize", schedule);
            window.removeEventListener("blur", cancel);
        };
    }, []);
    return (
        <>
            {active && (
                <BrowserViewportToolbar
                    key={JSON.stringify(current)}
                    current={current}
                    disabled={busy}
                    apply={apply}
                    match={() => match(true)}
                    close={close}
                />
            )}
            {change.error && <ErrorNotice error={change.error} />}
        </>
    );
}
