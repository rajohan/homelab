import { spawn, type SpawnOptions } from "node:child_process";

/** Start a development service and record its eventual exit, including launch failures.
 * @param binary - Executable selected for the local preview.
 * @param args - Individual arguments passed without a shell.
 * @param options - Environment and stream configuration for the child.
 * @returns The process handle and exit status for coordinated shutdown.
 */
export function startProcess(binary: string, args: string[], options: SpawnOptions) {
    const child = spawn(binary, args, { windowsHide: true, ...options });
    const exited = new Promise<number>((resolve) => {
        child.once("error", () => resolve(1));
        child.once("close", (code) => resolve(code ?? 1));
    });
    return { child, exited };
}
