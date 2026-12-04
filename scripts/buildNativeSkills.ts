import { createHash } from "node:crypto";
import { mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { setTimeout as delay } from "node:timers/promises";

import {
    nativeSkillEngine,
    skillEngineMaxBytes,
} from "@homelab/contracts/miraSkillEngine";

import { verifySkills } from "./verifySkills";

async function download(url: string): Promise<Buffer> {
    for (let attempt = 1; ; attempt++) {
        try {
            const response = await fetch(url, { signal: AbortSignal.timeout(60_000) });
            if (response.ok && response.body) {
                const chunks: Uint8Array[] = [];
                let size = 0;
                for await (const rawChunk of response.body) {
                    const chunk: unknown = rawChunk;
                    if (!(chunk instanceof Uint8Array))
                        throw new TypeError("Unexpected engine download bytes.");
                    size += chunk.length;
                    if (size > skillEngineMaxBytes)
                        throw new Error(
                            "The native skill engine exceeds its size limit."
                        );
                    chunks.push(chunk);
                }
                return Buffer.concat(chunks);
            }
            await response.body?.cancel();
            if (
                attempt === 3 ||
                (response.status < 500 && ![408, 429].includes(response.status))
            )
                throw new Error(
                    `The native skill engine download returned HTTP ${response.status}.`
                );
        } catch (error) {
            const networkFailure =
                error instanceof TypeError ||
                (error instanceof Error &&
                    ["AbortError", "TimeoutError"].includes(error.name));
            if (attempt === 3 || !networkFailure) throw error;
        }
        await delay(attempt * 500);
    }
}

/**
 * Install unchanged native skills and Impeccable's pinned sibling engine in the release.
 * @param command - Packaged native executable in the freshly cleaned build output.
 * @returns Completion after exact original sources and the verified engine are installed; no remote installer runs.
 */
export async function buildNativeSkills(command: string): Promise<void> {
    const packages = await verifySkills();
    for (const entry of packages) {
        const root = path.join(path.dirname(command), "skills", entry.id);
        const engine = nativeSkillEngine(entry, process.platform, process.arch);
        for (const [file, content] of Object.entries(entry.files)) {
            const target = path.join(root, file);
            await mkdir(path.dirname(target), { recursive: true });
            await writeFile(target, content, {
                encoding: "utf8",
                flag: "wx",
                mode: file === engine?.launcher ? 0o555 : 0o444,
            });
        }
        if (!engine) continue;
        const bytes = await download(engine.url);
        if (
            bytes.length === 0 ||
            createHash("sha256").update(bytes).digest("hex") !== engine.sha256
        )
            throw new Error(
                "The native skill engine differs from its upstream checksum."
            );
        const target = path.join(root, engine.path);
        await mkdir(path.dirname(target), { recursive: true });
        await writeFile(target, bytes, { flag: "wx", mode: 0o555 });
    }
}
