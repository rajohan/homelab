import { browserDeviceDownloadSchema } from "@homelab/contracts/miraBrowser";
import { desktopBrowserSocket } from "@homelab/mira/browsing/desktopBrowserSocket";
import { browserDownloadLimit } from "@homelab/mira/browsing/downloadTransfer";
import * as v from "valibot";

import { boundedRequestBody } from "../http/requestBody";
import type { OperationsContext } from "../operations/context";
import { OperationFailure } from "../operations/errors";
import { prepareBrowserDisplay } from "./browserDisplay";
import type {
    BrowserNavigationProof,
    DesktopBrowserNavigation,
} from "./desktopBrowserNavigation";

/** Deliver a confirmed page download to the requesting operator's device.
 * @returns An attachment response bound to the initiating session, or an actionable error status.
 */
export async function browserDeviceDownload(
    incoming: Request,
    context: OperationsContext,
    navigation: DesktopBrowserNavigation,
    createProof: () => Promise<BrowserNavigationProof>
) {
    const headers = {
        "Cache-Control": "private, no-store",
        "X-Content-Type-Options": "nosniff",
    };
    try {
        const access = await prepareBrowserDisplay(incoming, context);
        const { owner, accessId, epoch } = access.identity;
        if (!epoch || !access.control) throw new Error("Take control to download.");
        const proof = await createProof();
        let verified: boolean;
        if (access.desktopConnectionId)
            verified = await navigation.verified(
                {
                    owner,
                    accessId,
                    epoch,
                    connectionId: access.desktopConnectionId,
                    processId: access.processId,
                },
                proof,
                "download"
            );
        else {
            const human = await proof.verify();
            verified = human.kind === "human" && human.id === owner;
        }
        if (!verified)
            throw new OperationFailure("PRECONDITION_FAILED", "STEP_UP_REQUIRED");
        const body = await boundedRequestBody(incoming, 4096);
        if (!body) throw new Error("Download request too large.");
        const download = v.parse(browserDeviceDownloadSchema, await body.json());
        const signal = AbortSignal.any([incoming.signal, AbortSignal.timeout(32_000)]);
        const response = await fetch("http://localhost/device-download", {
            unix: desktopBrowserSocket(access.directory, access.hostId),
            method: "POST",
            redirect: "error",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
                owner,
                accessId,
                epoch,
                processId: access.processId,
                download,
            }),
            signal,
        });
        const size = Number(response.headers.get("Content-Length"));
        if (
            !response.ok ||
            !Number.isSafeInteger(size) ||
            size <= 0 ||
            size > browserDownloadLimit
        ) {
            await response.body?.cancel();
            throw new Error("Download did not complete.");
        }
        try {
            await access.verify();
            signal.throwIfAborted();
        } catch (error) {
            await response.body?.cancel();
            throw error;
        }
        return new Response(response.body, {
            headers: {
                ...headers,
                "Content-Type": "application/octet-stream",
                "Content-Length": String(size),
                "Content-Disposition": `attachment; filename*=UTF-8''${encodeURIComponent(download.name).replaceAll("'", "%27")}`,
            },
        });
    } catch (error) {
        if (error instanceof OperationFailure && error.message === "STEP_UP_REQUIRED")
            return Response.json({ code: "STEP_UP_REQUIRED" }, { status: 412, headers });
        return Response.json({ code: "DOWNLOAD_UNAVAILABLE" }, { status: 409, headers });
    }
}
