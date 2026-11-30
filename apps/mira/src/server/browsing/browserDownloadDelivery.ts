import { browserDeviceDownloadSchema } from "@homelab/contracts/miraBrowser";
import type { SQL } from "bun";
import * as v from "valibot";

import { enqueueMiraBrowserHumanCommand } from "../data/browserConsole";
import { readMiraBrowserLive } from "../data/browserLive";

const id = v.pipe(v.string(), v.uuid());
const envelope = v.strictObject({
    owner: id,
    accessId: id,
    epoch: id,
    processId: id,
    download: browserDeviceDownloadSchema,
});
type Pending = {
    processId: string;
    accessId: string;
    epoch: string;
    resolve: (bytes: Uint8Array) => void;
};

/** Deliver files only to the current HTTP request. Leaving the pane drops the reservation. */
export class BrowserDownloadDelivery {
    private readonly pending = new Map<string, Pending>();

    /** Receive a device-only transfer using the same human command and source checks as saving to chat.
     * @returns Verified bytes to the private dashboard connection. No file is stored in the chat.
     */
    async receive(client: SQL, hostId: string, request: Request) {
        const { owner, accessId, epoch, processId, download } = v.parse(
            envelope,
            await request.json()
        );
        const context = { client, owner, actor: "human:" + owner };
        const live = await readMiraBrowserLive(context, {
            owner,
            accessId,
            epoch,
            inputOnly: true,
        });
        if (
            live.hostId !== hostId ||
            live.processId !== processId ||
            this.pending.size >= 8
        )
            throw new Error("Browser changed or busy.");
        const signal = AbortSignal.any([request.signal, AbortSignal.timeout(30_000)]);
        const commandId = crypto.randomUUID();
        const reply = Promise.withResolvers<Uint8Array>();
        const abort = () => reply.reject(new Error("Download ended."));
        // Admission can still be pending when the operator disconnects.
        void reply.promise.catch(() => {});
        signal.addEventListener("abort", abort, { once: true });
        this.pending.set(commandId, {
            processId,
            accessId,
            epoch,
            resolve: reply.resolve,
        });
        try {
            signal.throwIfAborted();
            await enqueueMiraBrowserHumanCommand(context, {
                id: accessId,
                epoch,
                commandId,
                operation: {
                    method: "download",
                    destination: "device",
                    name: download.name,
                    origin: download.origin,
                    input: { observationId: download.observationId, ref: download.ref },
                },
            });
            signal.throwIfAborted();
            const bytes = await reply.promise;
            signal.throwIfAborted();
            return new Response(
                Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength),
                {
                    headers: {
                        "Content-Length": String(bytes.length),
                        "Cache-Control": "no-store",
                    },
                }
            );
        } finally {
            signal.removeEventListener("abort", abort);
            this.pending.delete(commandId);
        }
    }
    /** Resolve only the HTTP request for this exact committed human command and browser process.
     * @param id - One-time command ID.
     * @param processId - Process that completed the download.
     * @param accessId - Live browser grant.
     * @param epoch - Human control generation.
     * @param bytes - Completed, digest-verified file.
     */
    deliver(
        id: string,
        processId: string,
        accessId: string,
        epoch: string,
        bytes: Uint8Array
    ) {
        const waiting = this.pending.get(id);
        if (
            waiting?.processId === processId &&
            waiting.accessId === accessId &&
            waiting.epoch === epoch
        )
            waiting.resolve(bytes);
    }
}
