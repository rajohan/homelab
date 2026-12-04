import { spawnSync } from "node:child_process";
import { readFile } from "node:fs/promises";

import { sourceDependencyConfigSchema } from "@homelab/contracts/sourceDependencies";
import { parse } from "smol-toml";
import * as v from "valibot";

import releases from "../.release-please-manifest.json";
import information from "../package.json";
import { verifyNode } from "./verifyNode";
import { verifySkills } from "./verifySkills";

/**
 * Check formatting, lint and TypeScript without changing source files.
 * @returns Completion after checks finish; the first failing status is preserved.
 */
export async function main(): Promise<void> {
    verifyNode();
    const cargo = parse(
        await readFile(new URL("../Cargo.toml", import.meta.url), "utf8")
    );
    const { workspace } = v.parse(
        v.object({ workspace: v.object({ package: v.object({ version: v.string() }) }) }),
        cargo
    );
    if (
        workspace.package.version !== information.version ||
        releases["."] !== information.version
    ) {
        throw new Error(
            "package.json, Cargo.toml and the Release Please manifest must agree on the Homelab version."
        );
    }
    v.parse(sourceDependencyConfigSchema, information.config);
    await verifySkills();
    for (const command of ["format:check", "lint", "typecheck"]) {
        const npm = process.env.npm_execpath;
        if (!npm) throw new Error("Run the repository checks with npm run check.");
        const child = spawnSync(process.execPath, [npm, "run", command], {
            stdio: "inherit",
        });
        if (child.error) throw child.error;
        const result = child.status ?? 1;
        if (result !== 0) {
            process.exitCode = result;
            break;
        }
    }
}

if (import.meta.main) await main();
