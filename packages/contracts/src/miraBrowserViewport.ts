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

/** Default dimensions of the private Chromium display before a panel selects a size. */
export const serverBrowserScreen = { width: 1280, height: 800 } as const;
