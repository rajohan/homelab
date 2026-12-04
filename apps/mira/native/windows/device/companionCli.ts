import path from "node:path";
import type { Readable } from "node:stream";

import * as v from "valibot";

import { ComputerCompanion, ComputerConnectionError, computerOrigin } from "./companion";
import { computerConnectionWork } from "./companionWork";
import { readComputerCredential } from "./credentials";
import { installedComputerHost } from "./installedComputer";

const generation = v.strictObject({
    connectionId: v.pipe(v.string(), v.uuid()),
    desktop: v.boolean(),
    credential: v.pipe(
        v.string(),
        v.check((value) => readComputerCredential(value, "device") !== null)
    ),
});

/** Keep the consent and browser SDKs alive only until their native parent retires this generation. */
async function run(input: Readable, origin: string) {
    const stopped = new AbortController();
    const chunks = input.iterator({ destroyOnReturn: false });
    let header = Buffer.alloc(0);
    const close = () => stopped.abort();
    input.once("end", close);
    input.once("close", close);
    input.once("error", close);
    try {
        while (!stopped.signal.aborted) {
            const next = await chunks.next();
            if (next.done) return;
            const bytes = Buffer.from(next.value);
            if (header.length + bytes.length > 256)
                throw new Error("Invalid device generation.");
            header = Buffer.concat([header, bytes]);
            const newline = header.indexOf(10);
            if (newline === -1) continue;
            if (newline !== header.length - 1)
                throw new Error("Invalid device generation.");
            const binding = v.parse(generation, JSON.parse(header.toString("utf8")));
            await chunks.return?.();
            input.once("data", close);
            input.resume();
            if (input.readableEnded || input.destroyed || stopped.signal.aborted) return;
            const createHost = await installedComputerHost(origin, process.execPath);
            if (stopped.signal.aborted) return;
            const work = computerConnectionWork({
                companion: new ComputerCompanion(origin),
                credential: binding.credential,
                createHost,
                ...(binding.desktop
                    ? { browserDirectory: path.dirname(process.execPath) }
                    : {}),
            });
            await work({ connectionId: binding.connectionId, signal: stopped.signal });
            return;
        }
    } finally {
        close();
        input.pause();
        input.off("end", close);
        input.off("error", close);
        input.off("close", close);
        input.off("data", close);
        await chunks.return?.();
    }
}
/** Start the installed adapter with the native companion's private input pipe.
 * @param args - The fixed device-work command and owner's server origin.
 */
export async function runDeviceWork(args: readonly string[]): Promise<void> {
    try {
        if (
            process.platform !== "win32" ||
            args.length !== 2 ||
            args[0] !== "device-work" ||
            process.stdin.isTTY
        )
            throw new Error("Start device work from the paired Windows companion.");
        await run(process.stdin, computerOrigin(args[1]!));
    } catch (error) {
        process.stderr.write("Local device work ended without confirmed cleanup.\n");
        process.exitCode =
            error instanceof ComputerConnectionError && error.retryable ? 75 : 1;
    }
}

if (import.meta.main) await runDeviceWork(process.argv.slice(2));
