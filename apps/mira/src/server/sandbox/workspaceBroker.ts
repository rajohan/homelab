import { chmod, lstat, unlink } from "node:fs/promises";
import { createConnection } from "node:net";
import type { Duplex } from "node:stream";
import { setTimeout as delay } from "node:timers/promises";

import { type ServerWebSocket, type SQL } from "bun";
import * as v from "valibot";

import { browserDockerFrames } from "../browsing/attach";
import { browserDockerRequest } from "../browsing/docker";
import { activeMaintenanceWindow } from "../data/maintenanceWindow";
import { type LocalCodeBinding, localCodePermission } from "./localBinding";
import {
    saveWorkspaceCheckpoint,
    sweepWorkspaceCheckpoints,
    workspaceCheckpoint,
} from "./workspaceCheckpoints";
import { recoverWorkspaceContainer, WorkspaceContainer } from "./workspaceContainer";
import { WorkspaceSnapshotError } from "./workspaceSnapshotIssue";

const uuid = v.pipe(v.string(), v.uuid());
const maxFrame = 8 * 1024 * 1024;
const cwd = "/workspace/repo";
const path = "/run/mira-workspace/broker.sock";

interface Options {
    client: SQL;
    binding: LocalCodeBinding;
    socketPath: string;
    signal: AbortSignal;
}
interface Session {
    id: string;
    lease: string;
    owner: string;
    conversation: string;
    control: number;
    guest: WorkspaceContainer;
    controller: AbortController;
    ready: Promise<void>;
    revision?: string;
    checkpoint?: string;
    started: number;
    verifiedAt: number;
    prepareWaiters: number;
    closing?: Promise<void>;
    verifying?: Promise<void>;
    peers: Set<Channel>;
    snapshotActive: boolean;
}
interface Channel {
    session: Session;
    stream?: Duplex;
    peer?: ServerWebSocket<Channel>;
    pending: Set<string | number>;
}

function envelope(text: string) {
    const entry: unknown = JSON.parse(text);
    if (!entry || typeof entry !== "object" || Array.isArray(entry))
        throw new Error("Invalid workspace RPC.");
    const value = entry as Record<string, unknown>;
    const id = value.id;
    if (id !== undefined && typeof id !== "string" && typeof id !== "number")
        throw new Error("Invalid workspace RPC identifier.");
    return { value, id };
}

function submit(peer: ServerWebSocket<Channel>, message: string) {
    const { value, id } = envelope(message);
    if (typeof value.method !== "string")
        throw new Error("Expected a workspace request or notification.");
    const { pending, stream } = peer.data;
    if (id !== undefined && (pending.has(id) || pending.size >= 256))
        throw new Error("Workspace request window exhausted.");
    if (value.method === "environmentConfig/read") {
        // File and shell results are untrusted data. MCP configuration, however,
        // can launch processes in the controller. Never import it from this guest.
        if (id === undefined)
            throw new Error("Workspace configuration request needs an identifier.");
        const empty = { layers: [], cloudInsertionIndex: 0 };
        peer.sendText(
            JSON.stringify({
                id,
                result: {
                    userHomeDir: "file:///tmp",
                    codexHomeDir: "file:///tmp/.codex",
                    hostname: "main-workspace",
                    config: empty,
                    requirements: empty,
                },
            })
        );
        return;
    }
    if (id !== undefined) pending.add(id);
    stream!.write(message + "\n");
}

async function authority({ client, binding }: Options, id: string, lease: string) {
    if (!v.is(uuid, id) || !v.is(uuid, lease)) return null;
    const [run] = await client<{ owner: string; conversation: string }[]>`
        SELECT r.owner,r.conversation_id AS conversation FROM mira_runs r
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
        WHERE r.id=${id} AND r.lease_token=${lease} AND r.owner=${binding.owner}
          AND r.lease_expires_at>clock_timestamp() AND r.state='running' AND NOT r.cancel_requested
          AND r.manual AND r.automation_id IS NULL
          AND COALESCE(r.settings->>'executionTarget','main')='main'
          AND c.archived_at IS NULL AND c.deleted_at IS NULL
          AND NOT EXISTS(SELECT 1 FROM mira_calendar_events e WHERE e.mira_reminder_run_id=r.id)
          AND (r.task_id IS NULL OR EXISTS(SELECT 1 FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner
              AND t.deleted_at IS NULL AND t.assignee='mira' AND t.status NOT IN ('blocked','done')
              AND (t.work_stopped_at IS NULL OR t.work_stopped_at<r.created_at)
              AND (NOT r.task_auto_started OR (t.auto_start AND (t.auto_start_revoked_at IS NULL OR t.auto_start_revoked_at<r.created_at)))))`;
    if (!run) return null;
    const control = await localCodePermission(client, binding);
    return control === null ? null : { ...run, control };
}

async function vacantSocket() {
    const old = await lstat(path).catch((error: NodeJS.ErrnoException) => {
        if (error.code !== "ENOENT") throw error;
        return null;
    });
    if (!old) return;
    if (!old.isSocket()) throw new Error("Workspace socket path is not a socket.");
    const active = await new Promise<boolean>((resolve, reject) => {
        const socket = createConnection(path);
        socket.once("connect", () => {
            socket.destroy();
            resolve(true);
        });
        socket.once("error", (error: NodeJS.ErrnoException) => {
            socket.destroy();
            if (error.code === "ECONNREFUSED" || error.code === "ENOENT") resolve(false);
            else reject(error);
        });
    });
    if (active) throw new Error("Another workspace broker is already online.");
    await unlink(path);
}

function relay(peer: ServerWebSocket<Channel>) {
    const stream = peer.data.stream!;
    let pending: Buffer[] = [];
    let length = 0;
    const frame = browserDockerFrames((chunk) => {
        let pos = 0;
        while (pos < chunk.length) {
            const stop = chunk.indexOf(10, pos);
            const part = chunk.subarray(pos, stop === -1 ? chunk.length : stop);
            length += part.length;
            if (length > maxFrame) throw new Error("Workspace frame too large.");
            if (part.length > 0) pending.push(Buffer.from(part));
            if (stop === -1) break;
            const line = new TextDecoder("utf-8", { fatal: true }).decode(
                Buffer.concat(pending, length)
            );
            const { value, id } = envelope(line);
            // The guest can reply to actual forwarded requests and send lifecycle
            // notifications. It has no authority to request controller actions.
            if (id !== undefined) {
                if (value.method !== undefined || !peer.data.pending.delete(id))
                    throw new Error("Unsolicited workspace response.");
            } else if (typeof value.method !== "string")
                throw new Error("Invalid workspace notification.");
            if (!line || peer.sendText(line) === 0 || peer.getBufferedAmount() > maxFrame)
                throw new Error("Workspace receiver disconnected.");
            pending = [];
            length = 0;
            pos = stop + 1;
        }
    });
    stream.on("data", (chunk: Buffer) => {
        try {
            frame(chunk);
        } catch {
            peer.close(1011, "Invalid workspace stream");
        }
    });
    stream.once("error", () => peer.close(1011, "Workspace interrupted"));
    stream.once("close", () => peer.close(1000, "Workspace disconnected"));
}

/**
 * Expose the trusted code host only through the Compose Unix volume, with one bounded workspace slot.
 * @param options - Verified local binding, product database, Docker socket and process shutdown.
 * @param legacyIdle - Wait for an already claimed fixed-profile job before opening the slot.
 * @returns Local slot state and explicit shutdown; no public HTTP/TCP route is created.
 */
export async function startWorkspaceBroker(
    options: Options,
    legacyIdle: () => Promise<unknown> | undefined
) {
    const { client, signal } = options;
    const engine = { ...options, call: browserDockerRequest(options.socketPath) };
    await vacantSocket();
    let session: Session | undefined;
    let accepting = false;
    let lastClose: { id: string; lease: string; success: boolean } | undefined;
    function close(current: Session) {
        current.closing ??= (async () => {
            current.controller.abort();
            for (const channel of current.peers) {
                channel.peer?.close(1000, "Workspace closed");
                channel.stream?.destroy();
            }
            await current.ready.catch(() => {});
            let saved = false;
            try {
                if (current.checkpoint && current.revision)
                    await saveWorkspaceCheckpoint(
                        current.guest,
                        current.checkpoint,
                        current.revision,
                        AbortSignal.timeout(20_000)
                    );
                saved = true;
            } finally {
                try {
                    await current.guest.close();
                } finally {
                    lastClose = { id: current.id, lease: current.lease, success: saved };
                    if (session === current) session = undefined;
                }
            }
        })();
        return current.closing;
    }
    async function provision(current: Session) {
        const deadline = AbortSignal.any([
            signal,
            current.controller.signal,
            AbortSignal.timeout(180_000),
        ]);
        const outstanding = legacyIdle();
        if (outstanding)
            await Promise.race([
                outstanding,
                delay(1500, undefined, { signal: deadline }).then(() => {
                    throw new Error("Another Main job is active.");
                }),
            ]);
        if (await activeMaintenanceWindow(client))
            throw new Error("Main is draining for maintenance.");
        // Reconcile an uncertain creation/deletion from a previous request in
        // this same host process before allocating the deterministic slot.
        await recoverWorkspaceContainer(engine);
        const checkpoint = await workspaceCheckpoint(current.owner, current.conversation);
        try {
            const commit = await current.guest.prepare(checkpoint.revision, deadline);
            if (checkpoint.input) await current.guest.restore(checkpoint.input, deadline);
            deadline.throwIfAborted();
            const grant = await authority(options, current.id, current.lease);
            if (grant?.control !== current.control)
                throw new Error("Workspace authorization changed.");
            current.checkpoint = checkpoint.name;
            current.revision = commit;
        } finally {
            checkpoint.input?.destroy();
        }
    }
    // @ts-expect-error Bun 1.4.5 supports idleTimeout on Unix listeners, although its UnixServeOptions type omits it.
    const server = Bun.serve({
        unix: path,
        idleTimeout: 200,
        maxRequestBodySize: 256,
        async fetch(request, host) {
            if (!accepting || signal.aborted)
                return new Response("Workspace unavailable", { status: 503 });
            const run = request.headers.get("x-mira-run") ?? "";
            const authorization = request.headers.get("authorization") ?? "";
            const lease = authorization.startsWith("Bearer ")
                ? authorization.slice(7)
                : "";
            const route = new URL(request.url).pathname;
            try {
                const grant = await authority(options, run, lease);
                if (!grant)
                    return new Response("Workspace access expired", { status: 403 });
                if (route === "/prepare" && request.method === "POST") {
                    if (
                        session &&
                        (session.id !== run ||
                            session.lease !== lease ||
                            session.control !== grant.control ||
                            session.closing)
                    )
                        return new Response("Main workspace busy", { status: 409 });
                    if (!session) {
                        const current: Session = {
                            ...grant,
                            id: run,
                            lease,
                            guest: new WorkspaceContainer(engine, run),
                            controller: new AbortController(),
                            ready: Promise.resolve(),
                            started: Date.now(),
                            verifiedAt: Date.now(),
                            prepareWaiters: 0,
                            peers: new Set(),
                            snapshotActive: false,
                        };
                        session = current;
                        current.ready = provision(current);
                    }
                    const target = session;
                    target.prepareWaiters++;
                    let waiting = true;
                    const disconnected = () => {
                        if (!waiting) return;
                        waiting = false;
                        target.prepareWaiters--;
                        if (!target.revision && target.prepareWaiters === 0)
                            void close(target).catch(() => {});
                    };
                    request.signal.addEventListener("abort", disconnected, {
                        once: true,
                    });
                    if (request.signal.aborted) disconnected();
                    try {
                        await target.ready;
                    } catch {
                        await close(target);
                        throw new Error("Workspace preparation failed.");
                    } finally {
                        request.signal.removeEventListener("abort", disconnected);
                        if (waiting) target.prepareWaiters--;
                    }
                    if (session !== target || target.closing)
                        return new Response("Workspace closed", { status: 409 });
                    return Response.json({ cwd, commit: target.revision });
                }
                const current = session;
                if (
                    route === "/close" &&
                    request.method === "POST" &&
                    (!current || current.id !== run)
                ) {
                    if (
                        lastClose?.id === run &&
                        lastClose.lease === lease &&
                        !lastClose.success
                    )
                        return new Response(
                            "Workspace checkpoint could not be confirmed.",
                            { status: 503 }
                        );
                    return new Response(null, { status: 204 });
                }
                if (
                    route === "/close" &&
                    request.method === "POST" &&
                    current?.id === run &&
                    current.lease === lease &&
                    current.closing
                ) {
                    await current.closing;
                    return new Response(null, { status: 204 });
                }
                if (
                    !current ||
                    current.id !== run ||
                    current.lease !== lease ||
                    current.control !== grant.control ||
                    current.closing ||
                    !current.revision
                )
                    return new Response("Workspace is not ready", { status: 409 });
                if (route === "/close" && request.method === "POST") {
                    await close(current);
                    return new Response(null, { status: 204 });
                }
                if (route === "/exec" && request.method === "GET") {
                    if (current.peers.size >= 6)
                        return new Response("Workspace connection limit reached", {
                            status: 429,
                        });
                    const channel: Channel = { session: current, pending: new Set() };
                    current.peers.add(channel);
                    try {
                        await current.guest.verifyOffline();
                        channel.stream = await current.guest.connect(
                            current.controller.signal
                        );
                        current.controller.signal.throwIfAborted();
                        if (!host.upgrade(request, { data: channel }))
                            throw new Error("Upgrade required.");
                    } catch {
                        channel.stream?.destroy();
                        current.peers.delete(channel);
                        throw new Error("Workspace connection failed.");
                    }
                    return;
                }
                if (route === "/snapshot" && request.method === "POST") {
                    const input: unknown = await request.json();
                    if (
                        !v.is(
                            v.strictObject({
                                commit: v.pipe(v.string(), v.regex(/^[0-9a-f]{40}$/)),
                            }),
                            input
                        )
                    )
                        return new Response("Invalid base revision", { status: 400 });
                    if (current.snapshotActive)
                        return new Response("Snapshot already running", { status: 409 });
                    current.snapshotActive = true;
                    try {
                        const deadline = AbortSignal.any([
                            current.controller.signal,
                            AbortSignal.timeout(20_000),
                        ]);
                        await current.guest.verifyOffline();
                        let result: Response;
                        try {
                            const plan = await current.guest.snapshot(
                                input.commit,
                                deadline
                            );
                            result = new Response(plan, {
                                headers: {
                                    "content-type": "application/json",
                                    "cache-control": "no-store",
                                },
                            });
                        } catch (error) {
                            if (!(error instanceof WorkspaceSnapshotError)) throw error;
                            result = Response.json(
                                { snapshotIssue: error.issue },
                                { status: 422, headers: { "cache-control": "no-store" } }
                            );
                        }
                        const active = await authority(options, run, lease);
                        if (active?.control !== current.control)
                            return new Response("Workspace access expired", {
                                status: 403,
                            });
                        return result;
                    } finally {
                        current.snapshotActive = false;
                    }
                }
                return new Response("Unsupported workspace operation", { status: 404 });
            } catch {
                return new Response("The workspace operation could not be confirmed.", {
                    status: 503,
                });
            }
        },
        websocket: {
            data: {} as Channel,
            maxPayloadLength: maxFrame,
            backpressureLimit: maxFrame,
            closeOnBackpressureLimit: true,
            idleTimeout: 0,
            open(peer) {
                peer.data.peer = peer;
                relay(peer);
            },
            message(peer, message) {
                const { stream, session: active } = peer.data;
                if (
                    active.closing ||
                    !stream ||
                    typeof message !== "string" ||
                    !message ||
                    /[\r\n]/.test(message) ||
                    stream.writableLength + Buffer.byteLength(message) > maxFrame
                ) {
                    peer.close(1003, "Invalid workspace frame");
                    return;
                }
                try {
                    submit(peer, message);
                } catch {
                    peer.close(1003, "Invalid workspace request");
                }
            },
            close(peer) {
                peer.data.session.peers.delete(peer.data);
                peer.data.stream?.destroy();
            },
        },
    });
    let sweep = 0;
    let housekeeping: Promise<unknown> | undefined;
    try {
        await chmod(path, 0o600);
        await recoverWorkspaceContainer(engine);
        await sweepWorkspaceCheckpoints();
        accepting = true;
    } catch (error) {
        await server.stop(true);
        throw error;
    }
    const timer = setInterval(() => {
        const item = session;
        if (item && !item.closing && Date.now() - item.verifiedAt > 12_000) {
            void close(item).catch(() => {});
            return;
        }
        if (item && !item.closing && !item.verifying) {
            item.verifying = (async () => {
                const active = await authority(options, item.id, item.lease);
                if (
                    Date.now() - item.started > 7_000_000 ||
                    active?.control !== item.control
                )
                    throw new Error("Workspace lease expired.");
                if (item.revision) await item.guest.verifyOffline();
                item.verifiedAt = Date.now();
            })()
                .catch(() => close(item))
                .catch(() => {})
                .finally(() => {
                    delete item.verifying;
                });
        } else if (!item && !housekeeping && Date.now() > sweep) {
            sweep = Date.now() + 3_600_000;
            housekeeping = sweepWorkspaceCheckpoints()
                .catch(() => {})
                .finally(() => {
                    housekeeping = undefined;
                });
        }
    }, 2000);
    timer.unref();
    return {
        busy: () => Boolean(session),
        stop: async () => {
            accepting = false;
            clearInterval(timer);
            try {
                if (session) await close(session);
            } finally {
                await server.stop(true);
                await housekeeping;
            }
        },
    };
}
