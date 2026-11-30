import * as v from "valibot";

import { miraBrowserWorkspaceCommandSchema } from "./miraBrowser";

const uuid = v.pipe(v.string(), v.uuid());
export const desktopBrowserProtocol = 7;
export const desktopBrowserNavigationSchema = v.strictObject({
    epoch: uuid,
    commandId: uuid,
    command: v.pipe(
        miraBrowserWorkspaceCommandSchema,
        v.check(
            (command) => command.action !== "devtools" && command.action !== "viewport"
        )
    ),
});
export const desktopBrowserDeviceNavigationSchema = v.strictObject({
    ...desktopBrowserNavigationSchema.entries,
    connectionId: uuid,
    accessId: uuid,
});
export const desktopBrowserNavigationResultSchema = v.variant("status", [
    v.strictObject({ status: v.literal("accepted") }),
    v.strictObject({ status: v.literal("verify"), challengeId: uuid }),
    v.strictObject({ status: v.literal("unavailable") }),
]);
export const desktopBrowserMaximumBytes = 3 * 1024 * 1024;
export const desktopBrowserFileChunkBytes = 192 * 1024;
const profiles = v.strictObject({
    ownerId: uuid,
    profileIds: v.pipe(v.array(uuid), v.maxLength(4)),
});
export const desktopBrowserPollSchema = v.strictObject({
    protocol: v.picklist([6, desktopBrowserProtocol]),
    connectionId: uuid,
    ready: v.boolean(),
    sessionId: v.nullable(uuid),
    checkProfiles: v.optional(v.literal(true)),
    reply: v.optional(
        v.strictObject({ id: uuid, ok: v.boolean(), result: v.optional(v.unknown()) })
    ),
});
export const desktopBrowserDispatchSchema = v.variant("kind", [
    v.strictObject({
        kind: v.literal("idle"),
        profiles: v.optional(profiles),
        verification: v.optional(v.nullable(v.strictObject({ epoch: uuid, id: uuid }))),
    }),
    v.strictObject({ kind: v.literal("close") }),
    v.strictObject({
        kind: v.literal("work"),
        sessionId: uuid,
        verification: v.optional(v.nullable(v.strictObject({ epoch: uuid, id: uuid }))),
        id: uuid,
        body: v.object({ method: v.string(), params: v.unknown() }),
    }),
]);
export type DesktopBrowserPoll = v.InferOutput<typeof desktopBrowserPollSchema>;
export type DesktopBrowserDispatch = v.InferOutput<typeof desktopBrowserDispatchSchema>;
