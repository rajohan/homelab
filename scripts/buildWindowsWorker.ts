import { cp, mkdir, mkdtemp, readdir, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

import { buildWindowsCapture } from "./buildWindowsCapture";
import { buildWindowsNodeExecutable } from "./buildWindowsNodeExecutable";
import { buildWindowsWorkerHost } from "./buildWindowsWorkerHost";
import { copyDriverRuntime } from "./copyDriverRuntime";
import { verifyNode } from "./verifyNode";

/**
 * Package the Node.js worker with the locked SDK JavaScript, native DLL and N-API module.
 * @param outputRoot - Empty caller-owned package directory; no dependencies are fetched or patched.
 * @returns Paths to the fixed supervisor and self-contained worker runtime.
 */
export async function buildWindowsWorker(outputRoot: string) {
    if (
        process.platform !== "win32" ||
        process.arch !== "x64" ||
        !path.isAbsolute(outputRoot)
    )
        throw new Error("The Windows worker requires Windows x64 and absolute output.");
    verifyNode();
    await mkdir(outputRoot, { recursive: true });
    const entries = await readdir(outputRoot);
    if (entries.length > 0) throw new Error("Worker package output must be empty.");
    const { host } = await buildWindowsWorkerHost(outputRoot);
    const temporary = await mkdtemp(path.join(tmpdir(), "mira-capture-build-"));
    try {
        const capture = await buildWindowsCapture(temporary);
        await cp(capture, path.join(outputRoot, "mira-window-capture.exe"), {
            force: false,
            errorOnExist: true,
        });
    } finally {
        await rm(temporary, { recursive: true, force: true });
    }
    const worker = await buildWindowsNodeExecutable(outputRoot, "mira-computer-worker");
    await copyDriverRuntime(outputRoot);
    return { host, worker };
}

if (import.meta.main) {
    const [directory, ...extra] = process.argv.slice(2);
    if (!directory || !path.isAbsolute(directory) || extra.length > 0)
        throw new Error("Provide one absolute, empty worker package directory.");
    console.info(await buildWindowsWorker(directory));
}
