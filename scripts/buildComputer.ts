import { spawn } from "node:child_process";
import { once } from "node:events";
import { copyFile, mkdir, mkdtempDisposable, realpath } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { buildWindowsNativeResources } from "./buildWindowsNativeResources";
import { buildWindowsNodeExecutable } from "./buildWindowsNodeExecutable";
import { verifyNode } from "./verifyNode";

/**
 * Build the native companion, plus the local Windows device SDK adapter when required.
 * @param platform - Native Linux x64 or Windows x64; use the matching CI runner.
 * @param outputRoot - Optional isolated build directory for qualification; never cleaned by this builder.
 * @returns The executable path; distribution remains tied to the Homelab release process.
 */
export async function buildComputer(
    platform: "linux-x64" | "windows-x64",
    outputRoot?: string
): Promise<string> {
    const nativePlatform = `${process.platform === "win32" ? "windows" : process.platform}-${process.arch}`;
    if (platform !== nativePlatform)
        throw new Error(
            "Build the companion on a matching Linux x64 or Windows x64 runner."
        );
    verifyNode();
    const root = await realpath(fileURLToPath(new URL("..", import.meta.url)));
    const directory = path.join(
        outputRoot ?? path.join(root, "apps/mira/dist/computer"),
        platform
    );
    await mkdir(directory, { recursive: true });
    const outfile = path.join(
        directory,
        platform === "windows-x64" ? "mira-computer.exe" : "mira-computer"
    );
    const target =
        platform === "windows-x64"
            ? "x86_64-pc-windows-msvc"
            : "x86_64-unknown-linux-gnu";
    const targetDir = path.join(root, "target");
    await using scratch =
        platform === "windows-x64"
            ? await mkdtempDisposable(path.join(tmpdir(), "homelab-native-"))
            : undefined;
    const resource = scratch
        ? await buildWindowsNativeResources(scratch.path)
        : undefined;
    const native = spawn(
        "cargo",
        [
            resource ? "rustc" : "build",
            "--release",
            "--locked",
            "-p",
            "homelab-computer",
            "--target",
            target,
            "--target-dir",
            targetDir,
            ...(resource ? ["--", "-C", `link-arg=${resource}`] : []),
        ],
        {
            cwd: root,
            stdio: ["ignore", "inherit", "inherit"],
            windowsHide: true,
        }
    );
    await once(native, "close");
    if (native.exitCode !== 0) throw new Error("Native computer companion build failed.");
    const binary =
        platform === "windows-x64" ? "homelab-computer.exe" : "homelab-computer";
    await copyFile(path.join(targetDir, target, "release", binary), outfile);
    if (platform === "linux-x64") return outfile;
    await buildWindowsNodeExecutable(directory, "mira-device-work");
    return outfile;
}

if (import.meta.main) {
    const [platform, ...extra] = process.argv.slice(2);
    if (extra.length > 0 || (platform !== "linux-x64" && platform !== "windows-x64"))
        throw new Error(
            "Usage: node --import tsx scripts/buildComputer.ts <linux-x64|windows-x64>"
        );
    console.info(await buildComputer(platform));
}
