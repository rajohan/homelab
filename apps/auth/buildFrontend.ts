import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { createRequire } from "node:module";
import path from "node:path";

import { bundleWebPage, compile } from "../../scripts/webBundle";
import type * as LogoutRenderer from "./src/presentation/logout/logoutDocument";

/** Build the public identity pages and the sign-out templates consumed by the Rust issuer.
 * @param outdir - Output directory owned by the caller.
 */
export async function buildIdentityWeb(outdir: string) {
    const output = path.resolve(outdir);
    await bundleWebPage(import.meta.dirname, output, false);
    // Render the same React components with their compiled, scoped CSS at build time.
    const cache = path.resolve(import.meta.dirname, "../../.cache");
    await mkdir(cache, { recursive: true });
    const scratch = await mkdtemp(path.join(cache, "auth-logout-"));
    try {
        const source = path.join(import.meta.dirname, "src/presentation/logout");
        await compile({
            target: "node",
            entry: {
                presentation: path.join(source, "logoutDocument.ts"),
                logout: path.join(source, "logout.css"),
            },
            output: {
                path: scratch,
                filename: "[name].cjs",
                cssFilename: "[name].css",
                library: { type: "commonjs2" },
            },
            externals: [/^react(?:-dom)?(?:\/|$)/],
            optimization: { splitChunks: false },
        });
        const renderer = createRequire(import.meta.url)(
            path.join(scratch, "presentation.cjs")
        ) as typeof LogoutRenderer;
        const templates = renderer.buildLogoutDocuments(
            await readFile(path.join(scratch, "logout.css"), "utf8")
        );
        await writeFile(path.join(output, "logout.json"), JSON.stringify(templates));
    } finally {
        await rm(scratch, { recursive: true, force: true });
    }
}

if (import.meta.main) {
    const outdir = process.argv[2];
    if (!outdir) throw new Error("Pass an output directory for the identity web assets.");
    await buildIdentityWeb(outdir);
}
