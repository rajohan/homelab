import { readFileSync } from "node:fs";

/** Check that the local JavaScript runtime matches the pinned release toolchain. */
export function verifyNode() {
    const expected = readFileSync(
        new URL("../.node-version", import.meta.url),
        "utf8"
    ).trim();
    if (process.versions.node !== expected)
        throw new Error(`Use Node ${expected}; running ${process.versions.node}.`);
}
if (import.meta.main) verifyNode();
