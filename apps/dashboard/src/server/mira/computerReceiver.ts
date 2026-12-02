import { computerPublicationPreference } from "@homelab/contracts/miraComputerUpdates";
import {
    desktopBrowserDeviceNavigationSchema,
    desktopBrowserDispatchSchema,
    desktopBrowserPollSchema,
} from "@homelab/contracts/miraDesktopBrowserDevice";
import { findDesktopBrowserSocket } from "@homelab/mira/browsing/desktopBrowserSocket";
import {
    acceptMiraComputerAccess,
    pendingMiraComputerAccess,
    permitMiraComputerAccessLocally,
    stopMiraComputerAccessLocally,
} from "@homelab/mira/data/computerAccess";
import { requireComputerDevice } from "@homelab/mira/data/computerAuthority";
import {
    claimMiraComputerCommand,
    finishMiraComputerCommand,
} from "@homelab/mira/data/computerCommands";
import {
    connectMiraComputer,
    enrollMiraComputer,
    heartbeatMiraComputer,
} from "@homelab/mira/data/computers";
import { MiraFailure } from "@homelab/mira/data/context";
import type { SQL } from "bun";
import { Effect } from "effect";
import * as v from "valibot";

import { computerUpdate } from "./computerUpdate";
import type { DesktopBrowserNavigation } from "./desktopBrowserNavigation";

/** Maximum serialized screenshot completion accepted by the private HTTP listener. */
export const computerRequestMaximumBytes = 3 * 1024 * 1024;

const response = (status: number, data?: unknown) =>
    Response.json(data ?? { error: "Computer request was refused." }, {
        status,
        headers: { "cache-control": "no-store", "x-content-type-options": "nosniff" },
    });

async function body(request: Request, maximumBytes: number): Promise<unknown> {
    if (!request.body || Number(request.headers.get("content-length")) > maximumBytes)
        throw new Error("Invalid body.");
    const reader = request.body.getReader();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const deadline = new Promise<never>((_resolve, reject) => {
        timer = setTimeout(() => {
            reject(new Error("Body deadline."));
            void reader.cancel().catch(() => {});
        }, 5000);
    });
    const parts: Uint8Array[] = [];
    let length = 0;
    try {
        for (;;) {
            const next = await Promise.race([reader.read(), deadline]);
            if (next.done) break;
            const chunk: unknown = next.value;
            if (!(chunk instanceof Uint8Array) || length + chunk.length > maximumBytes) {
                await reader.cancel();
                throw new Error("Body limit.");
            }
            length += chunk.length;
            parts.push(chunk);
        }
        return JSON.parse(
            new TextDecoder("utf-8", { fatal: true }).decode(Buffer.concat(parts, length))
        );
    } finally {
        clearTimeout(timer);
        reader.releaseLock();
    }
}

/**
 * Accept bounded private device traffic without admitting browser credentials or public command producers.
 * @param client - Explicit database, supplied only when dashboard identity and operations are configured.
 * @param repository - Optional deployment-owned release source for authenticated client updates.
 * @param directory - Shared Mira storage containing the private browser host socket.
 * @param navigation - Dashboard-instance verifier for private paired-window navigation.
 * @returns A bounded machine-only receiver; its credential can never access tRPC or automation APIs.
 */
export function miraComputerReceiver(
    client?: SQL,
    repository?: string,
    directory?: string,
    navigation?: DesktopBrowserNavigation
) {
    let active = 0;
    let polling = 0;
    return async (request: Request): Promise<Response> => {
        if (!client) return response(503);
        const url = new URL(request.url);
        if (
            ![
                "/api/mira/computers/enroll",
                "/api/mira/computers/connect",
                "/api/mira/computers/browser/poll",
                "/api/mira/computers/browser/navigation",
                "/api/mira/computers/update",
                "/api/mira/computers/heartbeat",
                "/api/mira/computers/access/pending",
                "/api/mira/computers/access/accept",
                "/api/mira/computers/access/stop",
                "/api/mira/computers/access/permit",
                "/api/mira/computers/commands/claim",
                "/api/mira/computers/commands/finish",
            ].includes(url.pathname) ||
            url.search
        )
            return response(404);
        if (request.method !== "POST") return response(405);
        if (request.headers.has("origin") || request.headers.has("cookie"))
            return response(403);
        if (
            request.headers.get("content-type")?.split(";", 1)[0]?.trim() !==
            "application/json"
        )
            return response(415);
        const auth = request.headers.get("authorization") ?? "";
        if (!/^Bearer mira_(?:pair|device)_[a-f0-9-]{36}\.[A-Za-z0-9_-]{43}$/.test(auth))
            return response(403);
        const browserPoll = url.pathname.endsWith("/browser/poll");
        const localNavigation = url.pathname.endsWith("/browser/navigation");
        if (browserPoll ? polling >= 32 : active >= 8) return response(429);
        if (browserPoll) polling++;
        else active++;
        try {
            let input: unknown;
            try {
                let maximumBytes = 2048;
                if (url.pathname.endsWith("/commands/finish") || browserPoll)
                    maximumBytes = computerRequestMaximumBytes;
                else if (localNavigation) maximumBytes = 16 * 1024;
                input = await body(request, maximumBytes);
            } catch {
                return response(400);
            }
            const token = auth.slice(7);
            const result = await Effect.runPromise(
                Effect.tryPromise({
                    try: async () => {
                        if (localNavigation) {
                            const navigationRequest = v.parse(
                                desktopBrowserDeviceNavigationSchema,
                                input
                            );
                            if (!navigation)
                                throw new Error("Local navigation is unavailable.");
                            return await navigation.submit(
                                client,
                                token,
                                navigationRequest,
                                AbortSignal.any([
                                    request.signal,
                                    AbortSignal.timeout(9000),
                                ])
                            );
                        }
                        if (url.pathname.endsWith("/browser/poll")) {
                            const poll = v.parse(desktopBrowserPollSchema, input);
                            const identify = () =>
                                client.begin((query) =>
                                    requireComputerDevice(query, token, poll.connectionId)
                                );
                            const device = await identify();
                            const unix =
                                directory &&
                                (await findDesktopBrowserSocket(directory).catch(
                                    () => null
                                ));
                            if (!unix) return { kind: poll.sessionId ? "close" : "idle" };
                            const reply = await fetch("http://localhost/device", {
                                unix,
                                method: "POST",
                                body: JSON.stringify({
                                    owner: device.owner,
                                    deviceId: device.id,
                                    poll,
                                }),
                                signal: AbortSignal.any([
                                    request.signal,
                                    AbortSignal.timeout(6500),
                                ]),
                            });
                            if (!reply.ok) throw new Error("Browser host unavailable.");
                            const command = v.parse(
                                desktopBrowserDispatchSchema,
                                await reply.json()
                            );
                            if (command.kind === "work") await identify();
                            if (
                                command.kind === "idle" &&
                                poll.checkProfiles &&
                                poll.sessionId === null
                            ) {
                                const rows = await client<
                                    { id: string }[]
                                >`SELECT id FROM mira_browser_profiles WHERE owner=${device.owner} AND state<>'deleted' ORDER BY id LIMIT 5`;
                                if (rows.length <= 4)
                                    return {
                                        ...command,
                                        profiles: {
                                            ownerId: device.owner,
                                            profileIds: rows.map((row) => row.id),
                                        },
                                    };
                            }
                            if (navigation && poll.sessionId && command.kind !== "close")
                                return {
                                    ...command,
                                    verification: navigation.devicePrompt(
                                        device.owner,
                                        poll.sessionId,
                                        poll.connectionId
                                    ),
                                };
                            return command;
                        }
                        if (url.pathname.endsWith("/update")) {
                            v.parse(v.strictObject({}), input);
                            return await computerUpdate(
                                client,
                                repository,
                                token,
                                request.headers.get("prefer") ===
                                    computerPublicationPreference
                            );
                        }
                        if (url.pathname.endsWith("/commands/claim"))
                            return await claimMiraComputerCommand(client, token, input);
                        if (url.pathname.endsWith("/commands/finish"))
                            return await finishMiraComputerCommand(client, token, input);
                        if (url.pathname.endsWith("/access/pending"))
                            return await pendingMiraComputerAccess(client, token, input);
                        if (url.pathname.endsWith("/access/permit"))
                            return await permitMiraComputerAccessLocally(
                                client,
                                token,
                                input
                            );
                        if (url.pathname.endsWith("/access/accept"))
                            return await acceptMiraComputerAccess(client, token, input);
                        if (url.pathname.endsWith("/access/stop")) {
                            await stopMiraComputerAccessLocally(client, token, input);
                            return { stopped: true };
                        }
                        if (url.pathname.endsWith("/enroll"))
                            return await enrollMiraComputer(client, token, input);
                        if (url.pathname.endsWith("/heartbeat"))
                            return await heartbeatMiraComputer(client, token, input);
                        return await connectMiraComputer(client, token, input);
                    },
                    catch: (error: unknown) => error,
                }).pipe(Effect.result)
            );
            if (result._tag === "Success") return response(200, result.success);
            if (v.isValiError(result.failure)) return response(400);
            if (result.failure instanceof MiraFailure) return response(403);
            return response(503);
        } finally {
            if (browserPoll) polling--;
            else active--;
        }
    };
}
