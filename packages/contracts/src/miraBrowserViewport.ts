import { type HttpContracts, httpOperations } from "./generated/http";
import { checkBrowserViewerViewportOutput } from "./generated/httpValidators.js";

export const browserViewportLimit = httpOperations.browserViewerViewport.limits;
export type BrowserViewport =
    HttpContracts["browserViewerViewport"]["output"]["viewport"];
/** Check a viewport before offering it to the paired browser.
 * @param viewport - Candidate display mode and optional pixel dimensions.
 * @returns Whether the Rust viewer accepts these dimensions.
 */
export function validBrowserViewport(viewport: unknown): viewport is BrowserViewport {
    return checkBrowserViewerViewportOutput({ ok: true, viewport });
}

/** Default dimensions of the private Chromium display before a panel selects a size. */
export const serverBrowserScreen = { width: 1280, height: 800 } as const;
