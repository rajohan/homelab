import { chmod, lstat, unlink } from "node:fs/promises";

import {
    desktopBrowserMaximumBytes,
    desktopBrowserPollSchema,
} from "@homelab/contracts/miraDesktopBrowserDevice";
import { desktopBrowserViewerRequestSchema } from "@homelab/contracts/miraDesktopBrowserView";
import type { SQL } from "bun";
import * as v from "valibot";

import { readMiraBrowserLive } from "../data/browserLive";
import { BrowserDownloadDelivery } from "./browserDownloadDelivery";
import { DesktopBrowserRelay } from "./desktopBrowserRelay";
import { desktopBrowserSocket } from "./desktopBrowserSocket";

const uuid = v.pipe(v.string(), v.uuid());
const deviceEnvelope = v.strictObject({
    owner: uuid,
    deviceId: uuid,
    poll: desktopBrowserPollSchema,
});
const viewerEnvelope = v.strictObject({
    owner: uuid,
    accessId: uuid,
    epoch: v.nullable(uuid),
    request: desktopBrowserViewerRequestSchema,
});

/** Expose only the session-scoped browser protocol through the existing private shared directory.
 * @param client - Product database used to recheck operator identity and control generation.
 * @param directory - Browser host storage with owner-only IPC permissions.
 * @param hostId - Configured server host ID.
 * @returns An in-memory device registry and its listener cleanup.
 */
export async function serveDesktopBrowserHost(
    client: SQL,
    directory: string,
    hostId: string
) {
    const relay = new DesktopBrowserRelay();
    const downloads = new BrowserDownloadDelivery();
    const unix = desktopBrowserSocket(directory, hostId);
    // The live display host has already claimed this host ID and checked for a competing process.
    const existing = await lstat(unix).catch((error: unknown) => {
        if (error instanceof Error && "code" in error && error.code === "ENOENT")
            return null;
        throw error;
    });
    if (existing) {
        if (!existing.isSocket()) throw new Error("Invalid desktop browser socket.");
        await unlink(unix);
    }
    const server = Bun.serve({
        unix,
        development: false,
        maxRequestBodySize: desktopBrowserMaximumBytes,
        async fetch(request) {
            try {
                if (request.method !== "POST") return new Response(null, { status: 405 });
                const url = new URL(request.url);
                if (url.pathname === "/device-download")
                    return await downloads.receive(client, hostId, request);
                if (url.pathname === "/device") {
                    const { owner, deviceId, poll } = v.parse(
                        deviceEnvelope,
                        await request.json()
                    );
                    return Response.json(
                        await relay.poll({ owner, deviceId }, poll, request.signal)
                    );
                }
                if (url.pathname !== "/viewer")
                    return new Response(null, { status: 404 });
                const {
                    owner,
                    accessId,
                    epoch,
                    request: operation,
                } = v.parse(viewerEnvelope, await request.json());
                const link = relay.session(owner, accessId);
                if (!link) return new Response(null, { status: 409 });
                if (
                    operation.kind === "embed" &&
                    operation.computerId !== link.device.deviceId
                )
                    return new Response(null, { status: 403 });
                const input = operation.kind !== "preview";
                if (input && !epoch) return new Response(null, { status: 403 });
                const verify = async () => {
                    const current = await readMiraBrowserLive(
                        { client, owner, actor: `human:${owner}` },
                        { owner, accessId, epoch, ...(input ? { inputOnly: true } : {}) }
                    );
                    if (
                        current.hostId !== hostId ||
                        current.placement !== "windows" ||
                        (input && !current.control)
                    )
                        throw new Error("Browser authority changed.");
                    return current;
                };
                const { kind, ...params } = operation;
                const method = {
                    preview: "preview",
                    viewport: "operatorViewport",
                    input: "operatorInput",
                    clipboard: "operatorClipboard",
                    foreground: "operatorForeground",
                    embed: "operatorEmbed",
                    context: "operatorContext",
                    devtools: "operatorDevTools",
                }[kind];
                let payload: unknown = params;
                if (kind === "embed")
                    payload = {
                        tabId: operation.tabId,
                        documentId: operation.documentId,
                        ticket: operation.ticket,
                        ...(operation.takeover ? { takeover: true } : {}),
                        epoch,
                    };
                else if (kind === "input" || kind === "foreground")
                    payload = { ...params, epoch };
                const guard = (dispatch: () => Promise<unknown>) =>
                    client.begin(async (query) => {
                        // Handover and input share this fence. Waiting viewers hold no database lock.
                        const [row] = await query<
                            { held: boolean }[]
                        >`SELECT pg_try_advisory_xact_lock(hashtextextended(${"mira:browser:input:" + accessId},0)) AS held`;
                        if (!row?.held) throw new Error("Browser control is changing.");
                        return dispatch();
                    });
                const dispatch = () =>
                    link.request(
                        { method, params: payload },
                        link.signal,
                        async () => {
                            if (input) request.signal.throwIfAborted();
                            const state = await verify();
                            return state.controller === "human";
                        },
                        kind === "devtools" ? 7500 : 3500,
                        input ? guard : undefined
                    );
                const result =
                    operation.kind === "preview"
                        ? await link.capture(
                              epoch,
                              operation.previousFrame ?? null,
                              dispatch
                          )
                        : await dispatch();
                request.signal.throwIfAborted();
                await verify();
                return Response.json(result);
            } catch {
                return new Response(null, { status: 409 });
            }
        },
    });
    try {
        await chmod(unix, 0o600);
    } catch (error) {
        await server.stop(true);
        throw error;
    }
    const expiry = setInterval(() => relay.expire(), 1000);
    expiry.unref();
    return {
        downloads,
        relay,
        close: async () => {
            clearInterval(expiry);
            relay.expire(true);
            await server.stop(true);
        },
    };
}
