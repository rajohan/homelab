import { execFileSync, spawnSync } from "node:child_process";
import { realpathSync } from "node:fs";
import { fileURLToPath } from "node:url";

import { verifyNode } from "./verifyNode";

/** Verify the repository runtime and install development hooks for this checkout. */
export function main() {
    const repositoryRoot = realpathSync(fileURLToPath(new URL("..", import.meta.url)));
    verifyNode();
    const git = spawnSync("git", ["rev-parse", "--show-toplevel"], {
        encoding: "utf8",
        stdio: ["ignore", "pipe", "ignore"],
    });
    if (git.status === 0 && realpathSync(git.stdout.trim()) === repositoryRoot) {
        execFileSync(
            process.execPath,
            ["node_modules/lefthook/bin/index.js", "install"],
            { stdio: "inherit" }
        );
    } else {
        console.info(
            "This folder is not its own Git checkout; Git hooks were not installed."
        );
    }
    console.info(
        "Foundation ready. Run npm run dev to start the loopback-only applications."
    );
}
if (import.meta.main) main();
