import { realpath, rm } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { buildIdentityWeb } from "./buildIdentityWeb";
import { buildMiraRuntime } from "./buildMiraRuntime";
import { buildWeb } from "./buildWeb";

/**
 * Build the browser assets and pinned Codex runtime consumed by the Rust services.
 * @returns Completion after the selected builds and asset copies finish.
 */
export async function main(): Promise<void> {
    const repositoryRoot = await realpath(fileURLToPath(new URL("..", import.meta.url)));
    const applicationsRoot = path.resolve(repositoryRoot, "apps");

    const requested = process.argv.slice(2);
    const apps = requested.length === 0 ? ["auth", "dashboard", "mira"] : requested;

    if (apps.some((app) => !["auth", "dashboard", "mira"].includes(app))) {
        throw new Error("Usage: npm run build -- [auth|dashboard|mira]");
    }

    for (const app of apps) {
        const applicationRoot = path.resolve(applicationsRoot, app);
        const outputDirectory = path.resolve(applicationRoot, "dist");
        if (
            (await realpath(applicationRoot)) !== applicationRoot ||
            !outputDirectory.startsWith(`${applicationsRoot}${path.sep}`) ||
            path.basename(outputDirectory) !== "dist"
        ) {
            throw new Error("Refusing to clean output outside the selected application.");
        }
        await rm(outputDirectory, { recursive: true, force: true });

        if (app === "auth") await buildIdentityWeb(path.join(outputDirectory, "web"));
        if (app === "dashboard") await buildWeb();
        if (app === "mira") await buildMiraRuntime(path.join(outputDirectory, "runtime"));
    }
}

if (import.meta.main) await main();
