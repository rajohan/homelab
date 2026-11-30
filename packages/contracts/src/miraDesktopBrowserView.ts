import * as v from "valibot";

import {
    browserPageCoordinate,
    browserPageInputVariants,
    miraBrowserModifiers,
} from "./miraBrowser";
import { browserClipboardCommandSchema } from "./miraBrowserClipboard";
import { browserViewportSchema } from "./miraBrowserViewport";

const uuid = v.pipe(v.string(), v.uuid());
const dimension = v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(8192));
const pointer = {
    gestureId: uuid,
    x: browserPageCoordinate,
    y: browserPageCoordinate,
    modifiers: v.optional(
        v.pipe(v.array(v.picklist(miraBrowserModifiers)), v.maxLength(4))
    ),
};
const button = {
    button: v.picklist(["left", "middle", "right"]),
    clickCount: v.picklist([1, 2, 3]),
};
const input = v.variant("action", [
    ...browserPageInputVariants({}),
    v.strictObject({ action: v.literal("pointer_down"), ...pointer, ...button }),
    v.strictObject({ action: v.literal("pointer_move"), ...pointer }),
    v.strictObject({ action: v.literal("pointer_up"), ...pointer, ...button }),
    v.strictObject({ action: v.literal("pointer_cancel"), ...pointer }),
]);
export const desktopBrowserViewerRequestSchema = v.variant("kind", [
    v.strictObject({
        kind: v.literal("preview"),
        previousFrame: v.optional(v.nullable(uuid)),
    }),
    v.strictObject({
        kind: v.literal("viewport"),
        tabId: uuid,
        documentId: uuid,
        presentation: v.optional(v.picklist(["stream", "native"])),
        viewport: browserViewportSchema,
    }),
    v.strictObject({ kind: v.literal("foreground"), tabId: uuid, documentId: uuid }),
    v.strictObject({ kind: v.literal("devtools"), tabId: uuid, documentId: uuid }),
    v.strictObject({
        kind: v.literal("embed"),
        computerId: uuid,
        tabId: uuid,
        documentId: uuid,
        ticket: v.optional(uuid),
        takeover: v.optional(v.literal(true)),
    }),
    v.strictObject({
        kind: v.literal("context"),
        tabId: uuid,
        documentId: uuid,
        x: browserPageCoordinate,
        y: browserPageCoordinate,
    }),
    v.strictObject({
        kind: v.literal("input"),
        recipient: v.optional(uuid),
        tabId: uuid,
        documentId: uuid,
        input,
        preview: v.optional(v.strictObject({ previousFrame: v.nullable(uuid) })),
    }),
    v.strictObject({
        kind: v.literal("clipboard"),
        tabId: uuid,
        documentId: uuid,
        command: browserClipboardCommandSchema,
    }),
]);
const frameIdentity = {
    tabId: uuid,
    documentId: uuid,
    securityPrompt: v.optional(v.boolean()),
};
export const desktopBrowserViewerFrameSchema = v.strictObject({
    ...frameIdentity,
    width: dimension,
    height: dimension,
    frameId: v.optional(uuid),
    mediaType: v.literal("image/jpeg"),
    data: v.pipe(v.string(), v.minLength(4), v.maxLength(3 * 1024 * 1024), v.base64()),
});
export const desktopBrowserPreviewSchema = v.union([
    v.strictObject({ ...frameIdentity, pending: v.literal(true) }),
    v.strictObject({ ...frameIdentity, unchanged: v.literal(true), frameId: uuid }),
    desktopBrowserViewerFrameSchema,
]);
// Only standard cursor names cross the device boundary. Custom cursor image URLs stay on the page.
export const desktopBrowserCursorSchema = v.picklist([
    "default",
    "none",
    "context-menu",
    "help",
    "pointer",
    "progress",
    "wait",
    "cell",
    "crosshair",
    "text",
    "vertical-text",
    "alias",
    "copy",
    "move",
    "no-drop",
    "not-allowed",
    "grab",
    "grabbing",
    "all-scroll",
    "col-resize",
    "row-resize",
    "n-resize",
    "e-resize",
    "s-resize",
    "w-resize",
    "ne-resize",
    "nw-resize",
    "se-resize",
    "sw-resize",
    "ew-resize",
    "ns-resize",
    "nesw-resize",
    "nwse-resize",
    "zoom-in",
    "zoom-out",
]);
export const desktopBrowserViewerInputResultSchema = v.strictObject({
    effect: v.literal("unverified"),
    cursor: v.optional(v.fallback(desktopBrowserCursorSchema, "default")),
    preview: v.optional(desktopBrowserPreviewSchema),
});
export const desktopBrowserViewportResultSchema = v.strictObject({
    ok: v.literal(true),
    viewport: browserViewportSchema,
});
export const desktopBrowserWindowResultSchema = v.strictObject({
    ok: v.literal(true),
    focused: v.optional(v.boolean()),
});
export const desktopBrowserSurfaceSchema = v.strictObject({
    presentation: v.picklist(["available", "embedded", "detached"]),
    ticket: uuid,
    tabId: uuid,
    documentId: uuid,
});
export const desktopBrowserContextSchema = v.strictObject({
    link: v.nullable(
        v.pipe(
            v.string(),
            v.maxLength(2048),
            v.check((value) => {
                if (!URL.canParse(value)) return false;
                const url = new URL(value);
                return (
                    (url.protocol === "https:" || url.protocol === "http:") &&
                    !url.username &&
                    !url.password
                );
            })
        )
    ),
});
export type DesktopBrowserViewerRequest = v.InferOutput<
    typeof desktopBrowserViewerRequestSchema
>;
export type DesktopBrowserPageInput = v.InferOutput<typeof input>;
export type DesktopBrowserWindowAction = Extract<
    DesktopBrowserViewerRequest,
    { kind: "foreground" | "devtools" }
>["kind"];
