import { execFile } from "node:child_process";
import { lstat } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";
import { promisify } from "node:util";

import {
    desktopBrowserMaximumBytes,
    desktopBrowserNavigationSchema,
    type DesktopBrowserPoll,
    desktopBrowserProtocol,
} from "@homelab/contracts/miraDesktopBrowserDevice";
import * as v from "valibot";

import { computerEnvironment } from "../config/environment";
import { RpcProcess, RuntimeCleanupError } from "../runtime/rpcProcess";
import { type ComputerCompanion, isComputerCancellation } from "./companion";

const run = promisify(execFile);
const methods = new Set([
    "initialize",
    "control",
    "observe",
    "navigate",
    "act",
    "tabs",
    "workspace",
    "preview",
    "operatorInput",
    "operatorClipboard",
    "operatorForeground",
    "operatorViewport",
    "operatorEmbed",
    "operatorContext",
    "operatorDevTools",
    "clipboard",
    "fileGesture",
    "uploadBegin",
    "uploadPart",
    "uploadFinish",
    "downloadBegin",
    "downloadPart",
    "downloadFinish",
]);

/** Run the paired app's dedicated browser independently of screen-sharing consent.
 * @param companion - Existing authenticated, outbound-only computer client.
 * @param credential - Owner's OS-vault device credential.
 * @param connectionId - Exact current pairing generation.
 * @param directory - Verified installation directory of this companion.
 * @param signal - Stop or replacement of this device generation.
 * @returns Completion once any local browser has exited.
 */
export async function runDesktopBrowserDevice(
    companion: ComputerCompanion,
    credential: string,
    connectionId: string,
    directory: string,
    signal: AbortSignal
) {
    const command = path.join(directory, "mira-browser.exe");
    const file = await lstat(command).catch(() => null);
    if (!file?.isFile() || file.isSymbolicLink()) return;
    const env = computerEnvironment();
    let session: { id: string; worker: RpcProcess; verification?: string } | undefined;
    let ready = false;
    let nextProbe = 0;
    let profileCheck = 0;
    let lastProfiles = "";
    let reply: DesktopBrowserPoll["reply"];
    const close = async () => {
        if (session) await session.worker.close();
        session = undefined;
        reply = undefined;
        profileCheck = 0;
    };
    try {
        while (!signal.aborted) {
            if (session?.worker.signal.aborted) {
                ready = false;
                nextProbe = 0;
                await close();
            }
            if (!session && performance.now() >= nextProbe) {
                try {
                    await run(command, ["--available"], {
                        cwd: directory,
                        env,
                        windowsHide: true,
                        timeout: 4000,
                        signal,
                    });
                    ready = true;
                } catch {
                    ready = false;
                }
                // The installation is immutable during a connection. Every real worker also
                // checks the interactive desktop before opening a browser or accepting work.
                nextProbe = ready ? Infinity : performance.now() + 15_000;
            }
            signal.throwIfAborted();
            try {
                const started = performance.now();
                const work = await companion.browserPoll(
                    credential,
                    {
                        protocol: desktopBrowserProtocol,
                        connectionId,
                        sessionId: session?.id ?? null,
                        ready,
                        ...(!session && performance.now() >= profileCheck
                            ? { checkProfiles: true as const }
                            : {}),
                        ...(reply ? { reply } : {}),
                    },
                    signal
                );
                reply = undefined;
                if (work.kind === "close") {
                    await close();
                    continue;
                }
                if (
                    session &&
                    work.verification !== undefined &&
                    session.verification !== work.verification?.id
                ) {
                    await session.worker.request("verificationChanged", {
                        challenge: work.verification,
                    });
                    if (work.verification) session.verification = work.verification.id;
                    else delete session.verification;
                }
                if (work.kind === "idle") {
                    if (work.profiles && !session) {
                        const list = JSON.stringify(work.profiles);
                        if (list !== lastProfiles) {
                            const prune = run(command, ["--prune-profiles"], {
                                cwd: directory,
                                env,
                                windowsHide: true,
                                timeout: 8000,
                                maxBuffer: 1024,
                                signal,
                            });
                            prune.child.stdin?.on("error", () => {});
                            prune.child.stdin?.end(list + "\n");
                            await prune;
                            lastProfiles = list;
                        }
                        profileCheck = performance.now() + 60_000;
                    }
                    // Older deployments or temporarily unavailable hosts may answer immediately.
                    const wait = 500 - (performance.now() - started);
                    if (wait > 0) await delay(wait, undefined, { signal });
                    continue;
                }
                if (!ready || !methods.has(work.body.method))
                    throw new Error("Invalid browser work.");
                if (!session) {
                    if (work.body.method !== "initialize")
                        throw new Error("Browser session is unavailable.");
                    ready = false;
                    nextProbe = performance.now() + 15_000;
                    const worker = new RpcProcess({
                        command,
                        args: [],
                        cwd: directory,
                        env,
                        windowsHide: true,
                        stopViaStdin: true,
                        requireCleanExit: true,
                        requestTimeoutMs: 12_000,
                        maxFrameBytes: desktopBrowserMaximumBytes - 1024,
                        signal,
                        onRequest: async (event, stopped) => {
                            if (
                                event.method !== "operatorNavigation" ||
                                session?.id !== work.sessionId
                            )
                                throw new Error("Local browser command is unavailable.");
                            const command = v.parse(
                                desktopBrowserNavigationSchema,
                                event.params
                            );
                            return companion
                                .browserNavigation(
                                    credential,
                                    {
                                        ...command,
                                        accessId: work.sessionId,
                                        connectionId,
                                    },
                                    stopped
                                )
                                .catch(() => ({ status: "unavailable" }));
                        },
                    });
                    session = { id: work.sessionId, worker };
                } else if (
                    session.id !== work.sessionId ||
                    work.body.method === "initialize"
                )
                    throw new Error("Browser session changed.");
                try {
                    const result = await session.worker.request(
                        work.body.method,
                        work.body.params
                    );
                    if (work.body.method === "initialize") {
                        ready = true;
                        nextProbe = Infinity;
                    }
                    reply = { id: work.id, ok: true, result };
                } catch {
                    reply = { id: work.id, ok: false };
                }
            } catch (error) {
                if (error instanceof RuntimeCleanupError) throw error;
                await close();
                if (!signal.aborted) await delay(15_000, undefined, { signal });
            }
        }
    } catch (error) {
        // Normal generation cancellation still joins the native worker below.
        if (!isComputerCancellation(error, signal)) throw error;
    } finally {
        await close();
    }
}
