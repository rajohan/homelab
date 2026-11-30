import path from "node:path";

import tailwind from "bun-plugin-tailwind";

/** Bundle the same tab strip and address field for the isolated Windows chrome WebView.
 * @param root - Product source checkout.
 * @param scratch - Empty or build-owned directory for the bundled resources.
 * @returns Resource arguments for the Windows C# compiler.
 */
export async function buildWindowsBrowserChrome(root: string, scratch: string) {
    const ui = path.join(root, "apps/dashboard/src/browser/desktopBrowser");
    const bundle = await Bun.build({
        entrypoints: [path.join(ui, "main.tsx"), path.join(ui, "chrome.css")],
        outdir: scratch,
        target: "browser",
        env: "disable",
        minify: true,
        define: { "process.env.NODE_ENV": JSON.stringify("production") },
        plugins: [tailwind],
    });
    if (!bundle.success)
        throw new AggregateError(bundle.logs, "Browser navigation build failed.");
    return [
        `/resource:${path.join(ui, "index.html")},index.html`,
        ...["main.js", "chrome.css"].map(
            (name) => `/resource:${path.join(scratch, name)},${name}`
        ),
    ];
}
