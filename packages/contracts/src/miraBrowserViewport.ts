import * as v from "valibot";

export const browserViewportLimit = {
    minWidth: 240,
    maxWidth: 2560,
    minHeight: 200,
    maxHeight: 2160,
    pixels: 4_194_304,
} as const;
export const browserViewportSchema = v.union([
    v.strictObject({ mode: v.literal("auto") }),
    v.pipe(
        v.strictObject({
            mode: v.picklist(["panel", "desktop", "mobile"]),
            width: v.pipe(
                v.number(),
                v.integer(),
                v.minValue(browserViewportLimit.minWidth),
                v.maxValue(browserViewportLimit.maxWidth)
            ),
            height: v.pipe(
                v.number(),
                v.integer(),
                v.minValue(browserViewportLimit.minHeight),
                v.maxValue(browserViewportLimit.maxHeight)
            ),
        }),
        v.check(({ width, height }) => width * height <= browserViewportLimit.pixels)
    ),
]);
export type BrowserViewport = v.InferOutput<typeof browserViewportSchema>;

// Xvfb's physical screen, shared by the operator's display and input RFB connections.
export const serverBrowserScreen = { width: 1280, height: 800 } as const;

/** Fit a CSS viewport inside the server framebuffer without enlarging Chromium pixels.
 * @param viewport - The session's current responsive setting.
 * @returns Physical pixel dimensions and the transform used by Chromium and its viewer.
 */
export function serverBrowserProjection(viewport: BrowserViewport) {
    if (viewport.mode === "auto") return { ...serverBrowserScreen, scale: 1 };
    const scale = Math.min(
        1,
        serverBrowserScreen.width / viewport.width,
        serverBrowserScreen.height / viewport.height
    );
    return { width: viewport.width * scale, height: viewport.height * scale, scale };
}
