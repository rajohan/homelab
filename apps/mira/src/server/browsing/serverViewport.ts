import { execFile } from "node:child_process";
import { promisify } from "node:util";

import { browserWorkspaceWarning } from "@homelab/contracts/miraBrowser";
import {
    type BrowserViewport,
    serverBrowserScreen,
} from "@homelab/contracts/miraBrowserViewport";
import type { CDPSession, Page, Protocol } from "puppeteer-core";

const exec = promisify(execFile);
async function resizeScreen(viewport: BrowserViewport) {
    const { width, height } = viewport.mode === "auto" ? serverBrowserScreen : viewport;
    await exec(
        "/bin/sh",
        ["/opt/mira-browser/resize.sh", String(width), String(height)],
        {
            timeout: 3000,
            maxBuffer: 4096,
        }
    );
}

interface BrowserTab {
    page: Page;
    cdp: CDPSession;
}

/** Find DevTools windows belonging to this isolated browser.
 * @param control - Browser-level CDP connection.
 * @returns Open inspector targets, including detached windows.
 */
export async function browserInspectors(control: CDPSession) {
    const { targetInfos } = await control.send("Target.getTargets", {
        filter: [{ type: "page" }, { exclude: true }],
    });
    return targetInfos.filter((target) => target.url.startsWith("devtools:"));
}

/** Apply one responsive setting across the browser while preserving its native window state.
 * @param control - The isolated Chromium browser's connection.
 * @returns Session preference and apply/inherit operations for live tabs.
 */
export function createServerViewport(control: CDPSession) {
    let value: BrowserViewport = { mode: "auto" };
    const originalWindows = new Map<number, Protocol.Browser.WindowState>();
    const apply = async (cdp: CDPSession, viewport: BrowserViewport) => {
        if (viewport.mode === "auto") {
            await cdp.send("Emulation.clearDeviceMetricsOverride");
            return;
        }
        // Align the content origin with the X11 origin. Chromium's startup flags do
        // not put a subsequently created first window into native fullscreen.
        const { windowId, bounds } = await cdp.send("Browser.getWindowForTarget");
        if (bounds.windowState !== "fullscreen") {
            if (!originalWindows.has(windowId))
                originalWindows.set(windowId, bounds.windowState ?? "normal");
            await control.send("Browser.setWindowBounds", {
                windowId,
                bounds: { windowState: "fullscreen" },
            });
        }
        await cdp.send("Emulation.setDeviceMetricsOverride", {
            width: viewport.width,
            height: viewport.height,
            screenWidth: viewport.width,
            screenHeight: viewport.height,
            deviceScaleFactor: 1,
            mobile: viewport.mode === "mobile",
            scale: 1,
        });
    };
    const restoreWindows = async () => {
        for (const [windowId, windowState] of originalWindows) {
            await control
                .send("Browser.setWindowBounds", { windowId, bounds: { windowState } })
                .catch(() => {}); // The window may have closed with its last tab.
        }
        originalWindows.clear();
    };
    const set = async (tabs: Iterable<BrowserTab>, next: BrowserViewport) => {
        if (next.mode !== "auto") {
            const inspectors = await browserInspectors(control);
            if (inspectors.length > 0) return browserWorkspaceWarning.inspector;
        }
        const changed: BrowserTab[] = [];
        try {
            await resizeScreen(next);
            for (const tab of tabs) {
                if (tab.page.isClosed()) continue;
                changed.push(tab);
                await apply(tab.cdp, next);
            }
            if (next.mode === "auto") await restoreWindows();
        } catch (error) {
            // A disappearing X server can fail this rollback. Restore each live tab
            // independently and keep the original failure for the operator.
            await resizeScreen(value).catch(() => {});
            await Promise.allSettled(
                changed
                    .filter(({ page }) => !page.isClosed())
                    .map(({ cdp }) => apply(cdp, value))
            );
            if (value.mode === "auto") await restoreWindows();
            throw error;
        }
        value = next;
        return null;
    };
    return {
        get current() {
            return value;
        },
        set,
        inherit: async (cdp: CDPSession) => {
            if (value.mode !== "auto") await apply(cdp, value);
        },
    };
}
