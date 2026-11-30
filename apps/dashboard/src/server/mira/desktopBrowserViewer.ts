import { browserClipboardResultSchema } from "@homelab/contracts/miraBrowserClipboard";
import {
    desktopBrowserContextSchema,
    desktopBrowserPreviewSchema,
    desktopBrowserSurfaceSchema,
    desktopBrowserViewerInputResultSchema,
    type DesktopBrowserViewerRequest,
    desktopBrowserViewerRequestSchema,
    desktopBrowserViewportResultSchema,
    desktopBrowserWindowResultSchema,
} from "@homelab/contracts/miraDesktopBrowserView";
import { desktopBrowserSocket } from "@homelab/mira/browsing/desktopBrowserSocket";
import { Effect } from "effect";
import { imageSize } from "image-size";
import * as v from "valibot";

import { boundedRequestBody } from "../http/requestBody";
import { readBoundedJson } from "../integrations/http/readJson";
import type { OperationsContext } from "../operations/context";
import { prepareBrowserDisplay } from "./browserDisplay";
import type {
    BrowserNavigationProof,
    DesktopBrowserNavigation,
} from "./desktopBrowserNavigation";

/** Send one checked display request to the bound host. Returned pixels exist only in memory.
 * @param directory - Private browser socket directory from dashboard configuration.
 * @param hostId - Live host selected from the process lease.
 * @param owner - Signed-in human verified by the dashboard.
 * @param accessId - Active grant belonging to that human.
 * @param epoch - Current controller generation.
 * @param request - A passive preview or an input tied to a displayed document.
 * @param signal - Operator request lifetime, including a transport deadline.
 * @returns An untrusted host result bounded to the size of one display operation.
 */
export async function sendDesktopBrowserViewerRequest(
    directory: string,
    hostId: string,
    owner: string,
    accessId: string,
    epoch: string,
    request: DesktopBrowserViewerRequest,
    signal: AbortSignal
) {
    const response = await fetch("http://localhost/viewer", {
        unix: desktopBrowserSocket(directory, hostId),
        method: "POST",
        redirect: "error",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ owner, accessId, epoch, request }),
        signal,
    });
    return readBoundedJson(
        response,
        request.kind === "preview" || (request.kind === "input" && request.preview)
            ? 3 * 1024 * 1024 + 1024
            : 64 * 1024
    );
}

/** Serve one private page image or forward one operator input without replay.
 * @param incoming - Authenticated, same-origin POST, validated at the HTTP boundary.
 * @param context - Fresh human identity and the verifier used after the host replies.
 * @param navigation - Local-window authority shared with this dashboard's paired-device receiver.
 * @param createProof - Binds central verification to the cookie on this opening request.
 * @returns A non-cacheable JPEG with document identity, or an input receipt.
 */
export function desktopBrowserViewerRequest(
    incoming: Request,
    context: OperationsContext,
    navigation: DesktopBrowserNavigation,
    createProof: () => Promise<BrowserNavigationProof>
): Promise<Response> {
    const headers = {
        "Cache-Control": "private, no-store",
        "X-Content-Type-Options": "nosniff",
    };
    return Effect.runPromise(
        Effect.tryPromise({
            try: async () => {
                const access = await prepareBrowserDisplay(incoming, context);
                const { owner, accessId, epoch } = access.identity;
                if (access.placement !== "windows" || !epoch)
                    throw new Error("The Windows browser is unavailable.");
                const body = await boundedRequestBody(incoming, 64 * 1024);
                if (!body) throw new Error("Browser input is too large.");
                const request = v.parse(
                    desktopBrowserViewerRequestSchema,
                    await body.json()
                );
                if (request.kind !== "preview" && !access.control)
                    throw new Error("Take control to send input.");
                let proof: BrowserNavigationProof | undefined;
                if (request.kind === "foreground") {
                    if (!access.desktopConnectionId)
                        throw new Error("The paired PC changed.");
                    proof = await createProof();
                    const challenge = await navigation.foreground(
                        {
                            owner,
                            client: context.operations!.client,
                            actor: `human:${owner}`,
                        },
                        {
                            owner,
                            accessId,
                            epoch,
                            processId: access.processId,
                            connectionId: access.desktopConnectionId,
                        },
                        proof,
                        async () => {
                            await access.verify();
                            const result = await sendDesktopBrowserViewerRequest(
                                access.directory,
                                access.hostId,
                                owner,
                                accessId,
                                epoch,
                                request,
                                AbortSignal.timeout(9000)
                            );
                            v.parse(desktopBrowserWindowResultSchema, result);
                            await access.verify();
                        }
                    );
                    if (challenge)
                        return Response.json(
                            { status: "verify", challengeId: challenge },
                            { status: 202, headers }
                        );
                }
                const signal = AbortSignal.any([
                    incoming.signal,
                    AbortSignal.timeout(9000),
                ]);
                const result = await sendDesktopBrowserViewerRequest(
                    access.directory,
                    access.hostId,
                    owner,
                    accessId,
                    epoch,
                    request,
                    signal
                );
                await access.verify();
                signal.throwIfAborted();
                if (request.kind === "embed") {
                    const receipt = v.parse(desktopBrowserSurfaceSchema, result);
                    if (
                        !request.ticket &&
                        receipt.presentation === "available" &&
                        access.control &&
                        access.desktopConnectionId
                    )
                        navigation.bind(
                            {
                                owner,
                                accessId,
                                epoch,
                                processId: access.processId,
                                connectionId: access.desktopConnectionId,
                            },
                            await createProof()
                        );
                    return Response.json(receipt, { headers });
                }
                if (request.kind === "foreground" || request.kind === "devtools") {
                    const receipt = v.parse(desktopBrowserWindowResultSchema, result);
                    if (proof && access.desktopConnectionId)
                        navigation.bind(
                            {
                                owner,
                                accessId,
                                epoch,
                                processId: access.processId,
                                connectionId: access.desktopConnectionId,
                            },
                            proof
                        );
                    return Response.json(receipt, { headers });
                }
                if (request.kind === "viewport")
                    return Response.json(
                        v.parse(desktopBrowserViewportResultSchema, result),
                        {
                            headers,
                        }
                    );
                if (request.kind === "clipboard")
                    return Response.json(v.parse(browserClipboardResultSchema, result), {
                        headers,
                    });
                if (request.kind === "context")
                    return Response.json(v.parse(desktopBrowserContextSchema, result), {
                        headers,
                    });
                let frame: v.InferOutput<typeof desktopBrowserPreviewSchema>;
                let previousFrame: string | null | undefined;
                if (request.kind === "input") {
                    const receipt = v.parse(
                        desktopBrowserViewerInputResultSchema,
                        result
                    );
                    if (request.input.action === "move" && receipt.cursor)
                        return Response.json(
                            { effect: receipt.effect },
                            {
                                headers: {
                                    ...headers,
                                    "X-Browser-Cursor": receipt.cursor,
                                },
                            }
                        );
                    if (!request.preview || !receipt.preview)
                        return Response.json({ effect: receipt.effect }, { headers });
                    frame = receipt.preview;
                    previousFrame = request.preview.previousFrame;
                } else {
                    frame = v.parse(desktopBrowserPreviewSchema, result);
                    previousFrame = request.previousFrame;
                }
                const frameHeaders = {
                    ...headers,
                    "X-Browser-Document": frame.documentId,
                    "X-Browser-Tab": frame.tabId,
                    ...("frameId" in frame && frame.frameId
                        ? { "X-Browser-Frame": frame.frameId }
                        : {}),
                    ...(access.control && frame.securityPrompt
                        ? { "X-Browser-Windows-Security": "pending" }
                        : {}),
                };
                if ("pending" in frame)
                    return new Response(null, { status: 202, headers: frameHeaders });
                if ("unchanged" in frame) {
                    if (previousFrame !== frame.frameId)
                        throw new Error("Unexpected Windows browser frame.");
                    return new Response(null, { status: 204, headers: frameHeaders });
                }
                const image = Buffer.from(frame.data, "base64");
                const size = imageSize(image);
                if (
                    size.type !== "jpg" ||
                    size.width !== frame.width ||
                    size.height !== frame.height
                )
                    throw new Error("Invalid Windows browser preview.");
                return new Response(image, {
                    headers: {
                        ...frameHeaders,
                        "Content-Type": frame.mediaType,
                    },
                });
            },
            catch: () => new Error("Windows browser request did not complete."),
        })
    ).catch(() => Response.json({ ok: false }, { status: 409, headers }));
}
