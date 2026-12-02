import { lstat } from "node:fs/promises";
import { createServer } from "node:http";
import { createConnection, type Socket } from "node:net";

import { MiraFailure } from "../data/context";
import type { MiraClaim } from "../data/queue";
import { integrationBytes } from "../integrations/http";
import { parseSandboxEditPlan } from "./edits";
import { readWorkspaceSnapshotIssue } from "./workspaceSnapshotIssue";

const brokerPath = "/run/mira-workspace/broker.sock";

/** Adapt Codex's authenticated loopback WebSocket to the existing host's private Unix socket.
 * @param run - Fenced operator run with a server-issued lease.
 * @param signal - Lease expiry, operator cancellation or the executor shutting down.
 * @returns A run-scoped bridge or undefined when the workspace broker is not installed.
 */
export async function openWorkspaceBridge(
    run: Pick<MiraClaim, "id" | "conversationId" | "leaseToken">,
    signal: AbortSignal
) {
    const stat = await lstat(brokerPath).catch((error: NodeJS.ErrnoException) => {
        if (error.code !== "ENOENT") throw error;
        return null;
    });
    if (!stat?.isSocket()) return;
    signal.throwIfAborted();
    const bearer = crypto.randomUUID();
    const peers = new Set<Socket>();
    const server = createServer((_req, res) => res.writeHead(404).end());
    server.on("connection", (socket) => {
        peers.add(socket);
        socket.once("close", () => peers.delete(socket));
    });
    server.on("upgrade", (req, socket, head) => {
        const key = req.headers["sec-websocket-key"];
        if (
            signal.aborted ||
            req.method !== "GET" ||
            req.url !== "/exec" ||
            req.headers.authorization !== "Bearer " + bearer ||
            req.headers.upgrade?.toLowerCase() !== "websocket" ||
            req.headers["sec-websocket-version"] !== "13" ||
            typeof key !== "string" ||
            !/^[a-zA-Z0-9+/]{22}==$/.test(key)
        ) {
            socket.destroy();
            return;
        }
        const upstream = createConnection(brokerPath);
        const close = () => {
            upstream.destroy();
            socket.destroy();
        };
        upstream.on("error", close);
        socket.on("error", close);
        upstream.once("close", () => socket.destroy());
        socket.once("close", () => upstream.destroy());
        upstream.once("connect", () => {
            if (signal.aborted || socket.destroyed) {
                close();
                return;
            }
            upstream.write(
                [
                    "GET /exec HTTP/1.1",
                    "Host: localhost",
                    "Connection: Upgrade",
                    "Upgrade: websocket",
                    "Sec-WebSocket-Version: 13",
                    "Sec-WebSocket-Key: " + key,
                    "Authorization: Bearer " + run.leaseToken,
                    "X-Mira-Run: " + run.id,
                    "",
                    "",
                ].join("\r\n")
            );
            if (head.length > 0) upstream.write(head);
            upstream.pipe(socket);
            socket.pipe(upstream);
        });
    });
    await new Promise<void>((resolve, reject) => {
        server.once("error", reject);
        server.listen(0, "127.0.0.1", () => {
            server.off("error", reject);
            resolve();
        });
    });
    const close = () => {
        signal.removeEventListener("abort", close);
        server.close();
        for (const peer of peers) peer.destroy();
    };
    signal.addEventListener("abort", close, { once: true });
    if (signal.aborted) {
        close();
        signal.throwIfAborted();
    }
    const address = server.address();
    if (!address || typeof address === "string") {
        close();
        throw new Error("Workspace bridge did not bind to loopback.");
    }
    const headers = {
        "Content-Type": "application/json",
        Authorization: "Bearer " + run.leaseToken,
        "X-Mira-Run": run.id,
    };
    let prepared: Promise<{ commit: string }> | undefined;
    const prepare = async (actionSignal: AbortSignal) => {
        const response = await fetch("http://localhost/prepare", {
            unix: brokerPath,
            method: "POST",
            redirect: "error",
            headers,
            signal: AbortSignal.any([signal, actionSignal, AbortSignal.timeout(180_000)]),
        });
        if (!response.ok) {
            await response.body?.cancel();
            if (response.status === 409)
                throw new MiraFailure(
                    "CONFLICT",
                    "Another code workspace is active on Main. Try again when it finishes."
                );
            if (response.status === 403)
                throw new MiraFailure(
                    "FORBIDDEN",
                    "Access to the Main workspace expired or was paused."
                );
            throw new MiraFailure(
                "PRECONDITION_FAILED",
                "Main could not prepare the code workspace. Check the Main integration and retry."
            );
        }
        const bytes = await integrationBytes(response, 4096);
        const result: unknown = JSON.parse(new TextDecoder().decode(bytes));
        if (
            typeof result !== "object" ||
            result === null ||
            !("cwd" in result) ||
            result.cwd !== "/workspace/repo" ||
            !("commit" in result) ||
            typeof result.commit !== "string" ||
            !/^[a-f0-9]{40}$/.test(result.commit)
        )
            throw new Error("The Main host did not confirm the checkout.");
        return { commit: result.commit };
    };
    return {
        prepare(actionSignal: AbortSignal) {
            return (prepared ??= prepare(actionSignal).catch((error: unknown) => {
                prepared = undefined;
                throw error;
            }));
        },
        async release() {
            if (!prepared) return;
            await prepared;
            const response = await fetch("http://localhost/close", {
                unix: brokerPath,
                method: "POST",
                redirect: "error",
                headers,
                signal: AbortSignal.timeout(30_000),
            });
            await response.body?.cancel();
            if (!response.ok)
                throw new Error("The Main host did not confirm workspace cleanup.");
            prepared = undefined;
        },
        environment: {
            id: "main-" + run.conversationId,
            url: "ws://127.0.0.1:" + address.port + "/exec",
            cwd: "/workspace/repo",
            bearer,
        },
        async snapshot(commit: string, toolSignal: AbortSignal) {
            if (!/^[a-f0-9]{40}$/.test(commit))
                throw new Error("Choose the full base commit.");
            const response = await fetch("http://localhost/snapshot", {
                unix: brokerPath,
                method: "POST",
                redirect: "error",
                signal: AbortSignal.any([
                    signal,
                    toolSignal,
                    AbortSignal.timeout(60_000),
                ]),
                headers,
                body: JSON.stringify({ commit }),
            });
            if (response.status === 422) {
                const body = await integrationBytes(new Response(response.body), 2048);
                const issue = readWorkspaceSnapshotIssue(
                    JSON.parse(new TextDecoder().decode(body))
                );
                throw new MiraFailure(
                    "BAD_REQUEST",
                    issue?.message ?? "Main could not capture this workspace change."
                );
            }
            const bytes = await integrationBytes(response, 1_048_576 + 1);
            const document = new TextDecoder("utf-8", { fatal: true })
                .decode(bytes)
                .trimEnd();
            const plan = parseSandboxEditPlan(Buffer.from(document), commit);
            return { document, paths: plan.files.map((file) => file.path) };
        },
        close,
    };
}

export type WorkspaceBridge = NonNullable<
    Awaited<ReturnType<typeof openWorkspaceBridge>>
>;
