import type { UpdateTarget } from "./configuration";
import { updateSshArguments } from "./execution";

/**
 * Read bounded JSON from a code-owned inventory program over the target's pinned SSH connection.
 * @param target - Configured connection and host identity.
 * @param program - Fixed Python source shipped with the worker.
 * @param signal - Worker cancellation and observation deadline.
 * @param input - Optional nonsecret target metadata, sent only on stdin.
 * @returns Untrusted JSON for the collector's own schema validation.
 */
export async function observeUpdateTarget(
    target: UpdateTarget,
    program: string,
    signal: AbortSignal,
    input?: object
): Promise<unknown> {
    signal.throwIfAborted();
    const process = Bun.spawn(updateSshArguments(target, program), {
        stdin: input ? new TextEncoder().encode(JSON.stringify(input)) : "ignore",
        stdout: "pipe",
        stderr: "ignore",
        signal,
        env: { PATH: "/usr/bin:/bin", LANG: "C", HOME: "/nonexistent" },
    });
    try {
        const decoder = new TextDecoder("utf-8", { fatal: true });
        let output = "";
        let size = 0;
        for await (const bytes of process.stdout) {
            size += bytes.length;
            if (size > 2_000_000)
                throw new Error("Software observation exceeded its budget");
            output += decoder.decode(bytes, { stream: true });
        }
        output += decoder.decode();
        if ((await process.exited) !== 0) throw new Error("Software observation failed");
        return JSON.parse(output) as unknown;
    } finally {
        if (process.exitCode === null) process.kill();
        await process.exited;
    }
}
