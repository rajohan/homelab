import path from "node:path";

import tailwind from "bun-plugin-tailwind";

import {
    logoutDocument,
    logoutStyleHash,
    logoutSubmitScript,
} from "./src/presentation/logout/logoutDocument";

/** Build the public identity pages and the sign-out templates consumed by the Rust issuer.
 * @param outdir - Output directory owned by the caller.
 */
export async function buildIdentityWeb(outdir: string) {
    const result = await Bun.build({
        entrypoints: [path.join(import.meta.dir, "src/index.html")],
        target: "browser",
        outdir,
        publicPath: "/",
        naming: {
            entry: "[name].[ext]",
            chunk: "assets/[name]-[hash].[ext]",
            asset: "assets/[name]-[hash].[ext]",
        },
        minify: true,
        plugins: [tailwind],
    });
    if (!result.success)
        throw new AggregateError(result.logs, "Identity frontend build failed.");
    await Bun.write(
        path.join(outdir, "logout.json"),
        JSON.stringify({
            confirm: logoutDocument("confirm", "<!--FORM-->"),
            finishing: logoutDocument("finishing", "<!--FORM-->", logoutSubmitScript),
            complete: logoutDocument("complete"),
            styleHash: logoutStyleHash,
            scriptHash: new Bun.CryptoHasher("sha256")
                .update(logoutSubmitScript)
                .digest("base64"),
        })
    );
}

if (import.meta.main) {
    const outdir = process.argv[2];
    if (!outdir) throw new Error("Pass an output directory for the identity web assets.");
    await buildIdentityWeb(outdir);
}
