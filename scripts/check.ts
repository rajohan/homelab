import { sourceDependencyConfigSchema } from "@homelab/contracts/sourceDependencies";
import * as v from "valibot";

import releases from "../.release-please-manifest.json";
import cargo from "../Cargo.toml";
import information from "../package.json";
import { verifyBun } from "./verifyBun";
import { verifySkills } from "./verifySkills";

/**
 * Check formatting, lint and TypeScript without changing source files.
 * @returns Completion after checks finish; the first failing status is preserved.
 */
export async function main(): Promise<void> {
    await verifyBun();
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
        const child = Bun.spawn([process.execPath, "run", command], {
            stdin: "inherit",
            stdout: "inherit",
            stderr: "inherit",
        });
        const result = await child.exited;
        if (result !== 0) {
            process.exitCode = result;
            break;
        }
    }
}

if (import.meta.main) await main();
