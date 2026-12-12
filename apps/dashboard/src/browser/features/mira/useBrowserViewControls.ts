import type { DesktopBrowserWindowAction } from "@homelab/contracts/miraDesktopBrowserView";
import { type RefObject, useImperativeHandle, useReducer } from "react";

const scales = [1, 1.25, 1.5, 2, 3] as const;

export interface BrowserViewControls {
    readonly refreshPreview?: () => void;
    readonly openOnPc: (() => void) | null;
    readonly allowForeground?: () => Promise<void> | undefined;
    readonly devtools: (() => void) | null;
    /** The scale of the picture in percent. */
    readonly zoom: number;
    readonly zoomIn: (() => void) | null;
    readonly zoomOut: (() => void) | null;
    readonly fit: (() => void) | null;
    /** A copy of the picture the view shows now. */
    readonly picture: () => Promise<ImageBitmap>;
}

/** Bind the shared browser menu to the visible viewport.
 * @param ready - Whether the viewport has a verified display.
 * @param publish - Parent callback used by the shared menu.
 * @param picture - Copies the picture the viewport shows now.
 * @param openWindow - Open the browser window or the selected tab's developer tools on the paired PC.
 * @param wakePreview - Wake a polling viewport after an operator navigation.
 * @param allowForeground - Grant local window focus for the operator's explicit opening confirmation.
 * @returns The current scale and zoom dispatcher for keyboard interactions.
 */
export function useBrowserViewControls(
    ready: boolean,
    publish: (controls: BrowserViewControls | null) => void,
    picture: RefObject<(() => Promise<ImageBitmap>) | null>,
    openWindow: RefObject<
        ((action: DesktopBrowserWindowAction) => Promise<void>) | null
    > | null = null,
    wakePreview?: RefObject<(() => void) | null>,
    allowForeground?: RefObject<(() => Promise<void>) | null>
) {
    const [level, changeZoom] = useReducer(
        (current: number, action: "in" | "out" | "fit") =>
            action === "fit"
                ? 0
                : Math.max(
                      0,
                      Math.min(current + (action === "in" ? 1 : -1), scales.length - 1)
                  ),
        0
    );
    useImperativeHandle<BrowserViewControls | null, BrowserViewControls | null>(
        publish,
        () =>
            ready
                ? {
                      ...(wakePreview
                          ? { refreshPreview: () => wakePreview.current?.() }
                          : {}),
                      ...(allowForeground
                          ? { allowForeground: () => allowForeground.current?.() }
                          : {}),
                      openOnPc: openWindow
                          ? () => void openWindow.current?.("foreground")
                          : null,
                      devtools: openWindow
                          ? () => void openWindow.current?.("devtools")
                          : null,
                      zoom: (scales[level] ?? 1) * 100,
                      zoomIn: level < scales.length - 1 ? () => changeZoom("in") : null,
                      zoomOut: level > 0 ? () => changeZoom("out") : null,
                      fit: level > 0 ? () => changeZoom("fit") : null,
                      picture: async () => {
                          if (!picture.current)
                              throw new Error("The browser shows no picture.");
                          return picture.current();
                      },
                  }
                : null,
        [ready, level, picture, openWindow, wakePreview, allowForeground]
    );
    return { scale: scales[level] ?? 1, changeZoom };
}
