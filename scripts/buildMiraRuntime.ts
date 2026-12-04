import { cp, mkdir } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";

import { buildNativeSkills } from "./buildNativeSkills";
import { buildSystemSkills } from "./buildSystemSkills";

/**
 * Package the frozen Codex executable, companion host and reviewed skills.
 * @param destination - New runtime directory in the application build.
 * @returns Completion after the executables and skill manifests are installed.
 */
export async function buildMiraRuntime(destination: string): Promise<void> {
    const triples: Record<string, string> = {
        "linux-x64": "x86_64-unknown-linux-musl",
        "linux-arm64": "aarch64-unknown-linux-musl",
        "darwin-x64": "x86_64-apple-darwin",
        "darwin-arm64": "aarch64-apple-darwin",
        "win32-x64": "x86_64-pc-windows-msvc",
        "win32-arm64": "aarch64-pc-windows-msvc",
    };
    const platform = `${process.platform}-${process.arch}`;
    const triple = triples[platform];
    if (!triple) throw new Error("Unsupported Mira runtime platform.");
    const codexManifest = createRequire(import.meta.url).resolve(
        "@openai/codex/package.json"
    );
    const nativeRoot = path.dirname(
        createRequire(codexManifest).resolve(`@openai/codex-${platform}/package.json`)
    );
    const extension = process.platform === "win32" ? ".exe" : "";
    await mkdir(destination, { recursive: true });
    // Code mode discovers its host beside the native Codex executable.
    for (const binary of ["codex", "codex-code-mode-host"]) {
        const executable = binary + extension;
        await cp(
            path.join(nativeRoot, "vendor", triple, "bin", executable),
            path.join(destination, executable)
        );
    }
    await buildSystemSkills(path.join(destination, "codex" + extension));
    await buildNativeSkills(path.join(destination, "codex" + extension));
}

if (import.meta.main) {
    const [destination, ...other] = process.argv.slice(2);
    if (!destination || other.length > 0 || !path.isAbsolute(destination))
        throw new Error("Provide an absolute output directory for the Mira runtime.");
    await buildMiraRuntime(destination);
}
