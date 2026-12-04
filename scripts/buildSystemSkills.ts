import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, mkdtemp, readdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import path from "node:path";

import manifest from "../package.json" with { type: "json" };

/** Extract system-skill fingerprints from the same native binary shipped by the build.
 * @param command - Absolute packaged Codex executable from the frozen install.
 * @returns Completion after writing its generated manifest and removing the temporary profile.
 */
export async function buildSystemSkills(command: string): Promise<void> {
    const temporary = await mkdtemp(path.join(tmpdir(), "homelab-codex-build-"));
    try {
        const config = {
            command,
            codexHome: path.join(temporary, "home"),
            workspace: path.join(temporary, "workspace"),
        };
        await mkdir(config.codexHome, { mode: 0o700 });
        await mkdir(config.workspace, { mode: 0o700 });
        const env: Record<string, string> = {
            CODEX_HOME: config.codexHome,
            HOME: config.codexHome,
            USERPROFILE: config.codexHome,
        };
        for (const key of [
            "PATH",
            "Path",
            "SystemRoot",
            "WINDIR",
            "TEMP",
            "TMP",
            "TMPDIR",
        ])
            if (process.env[key]) env[key] = process.env[key];
        const version = spawnSync(command, ["--version"], {
            cwd: config.workspace,
            env,
            timeout: 30_000,
            killSignal: "SIGKILL",
            encoding: "utf8",
            stdio: ["ignore", "pipe", "pipe"],
            windowsHide: true,
        });
        if (version.error || version.status !== 0)
            throw new Error(
                `Codex version check failed (exit=${version.status}, signal=${version.signal}): ${version.error?.message ?? version.stderr?.trim()}`
            );
        if (
            version.stdout.trim() !==
            `codex-cli ${manifest.dependencies["@openai/codex"]}`
        )
            throw new Error("The packaged Codex executable does not match package.json.");
        const runtime = spawn(command, ["app-server", "--listen", "stdio://"], {
            cwd: config.workspace,
            env,
            stdio: ["pipe", "pipe", "pipe"],
            windowsHide: true,
        });
        let failure: Error | undefined;
        let stderr = "";
        runtime.stderr.setEncoding("utf8").on("data", (chunk: string) => {
            stderr = (stderr + chunk).slice(-2048);
        });
        runtime.once("error", (error) => {
            failure = error;
        });
        const closed = new Promise<{
            code: number | null;
            signal: NodeJS.Signals | null;
        }>((resolve) => {
            runtime.once("close", (code, signal) => resolve({ code, signal }));
        });
        let timedOut = false;
        const deadline = setTimeout(() => {
            timedOut = true;
            runtime.kill("SIGKILL");
        }, 120_000);
        runtime.stdin.on("error", (error) => {
            failure = error;
            runtime.kill("SIGKILL");
        });
        try {
            runtime.stdin.write(
                JSON.stringify({
                    id: 1,
                    method: "initialize",
                    params: {
                        clientInfo: { name: "homelab_build", version: manifest.version },
                        capabilities: { experimentalApi: true },
                    },
                }) + "\n"
            );
            let initialized = false;
            let pending = "";
            runtime.stdout.setEncoding("utf8");
            for await (const chunk of runtime.stdout) {
                if (typeof chunk !== "string")
                    throw new TypeError("Invalid Codex build response.");
                pending += chunk;
                if (pending.length > 1_000_000)
                    throw new Error("Unexpected Codex build response.");
                let newline: number;
                while ((newline = pending.indexOf("\n")) >= 0) {
                    const message = JSON.parse(pending.slice(0, newline)) as {
                        id?: number;
                        error?: unknown;
                        result?: unknown;
                    };
                    pending = pending.slice(newline + 1);
                    if (message.id !== 1) continue;
                    if (message.error || !message.result)
                        throw new Error("Codex build initialization failed.");
                    initialized = true;
                    runtime.stdin.end(JSON.stringify({ method: "initialized" }) + "\n");
                }
            }
            const { code, signal } = await closed;
            if (code !== 0 || !initialized || timedOut || failure) {
                const phase = initialized
                    ? "closing after initialization"
                    : "waiting for initialization";
                const reason = timedOut
                    ? "120 s timeout"
                    : (failure?.message ?? "process ended");
                throw new Error(
                    `Codex build discovery failed while ${phase} (${reason}, exit=${code}, signal=${signal}). ${stderr.trim()}`
                );
            }
        } finally {
            clearTimeout(deadline);
            runtime.kill("SIGKILL");
            await closed;
        }
        const entries: Record<string, string | null> = {};
        async function visit(directory: string, prefix = ""): Promise<void> {
            for (const entry of await readdir(directory, { withFileTypes: true })) {
                if (!prefix && entry.name === ".codex-system-skills.marker") continue;
                const file = path.join(directory, entry.name);
                const key = prefix + entry.name;
                if (entry.isDirectory()) {
                    entries[key + "/"] = null;
                    await visit(file, key + "/");
                } else if (entry.isFile()) {
                    entries[key] = createHash("sha256")
                        .update(await readFile(file))
                        .digest("hex");
                } else
                    throw new Error(
                        "Unexpected entry in the packaged Codex skill bundle."
                    );
            }
        }
        await visit(path.join(config.codexHome, "skills", ".system"));
        if (!Object.keys(entries).some((file) => file.endsWith("/SKILL.md")))
            throw new Error("The packaged Codex skill bundle is empty.");
        await writeFile(
            path.join(path.dirname(command), "system-skills.json"),
            JSON.stringify({ version: manifest.dependencies["@openai/codex"], entries })
        );
    } finally {
        await rm(temporary, { recursive: true, force: true });
    }
}
