import { cp, mkdir, writeFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import tailwind from "bun-plugin-tailwind";

/** Build public dashboard files for the native Rust web server.
 * @returns Completion after every browser asset and the install manifest are ready.
 */
export async function buildWeb() {
    const root = fileURLToPath(new URL("../", import.meta.url));
    const application = path.join(root, "apps/dashboard");
    const output = path.join(application, "dist/web");
    await mkdir(output, { recursive: true });
    const result = await Bun.build({
        entrypoints: [path.join(application, "src/index.html")],
        outdir: output,
        target: "browser",
        publicPath: "/",
        naming: {
            entry: "[name].[ext]",
            chunk: "assets/[name]-[hash].[ext]",
            asset: "assets/[name]-[hash].[ext]",
        },
        reactCompiler: true,
        reactCompilerOutputMode: "client",
        env: "disable",
        sourcemap: "none",
        splitting: true,
        minify: { whitespace: true, syntax: true, identifiers: false, keepNames: true },
        define: {
            "process.env.NODE_ENV": JSON.stringify("production"),
        },
        plugins: [tailwind],
    });
    if (!result.success)
        throw new AggregateError(result.logs, "Dashboard browser build failed.");
    await cp(
        path.join(root, "packages/ui/src/assets/rajohan.svg"),
        path.join(output, "app-icon.svg")
    );
    await writeFile(path.join(output, ".homelab-browser-build"), "homelab-dashboard\n");
}
if (import.meta.main) await buildWeb();
