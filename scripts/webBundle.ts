import { createHash } from "node:crypto";
import { mkdir, readFile } from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";

import { rspack, type Configuration } from "@rspack/core";

const root = fileURLToPath(new URL("../", import.meta.url));
const tailwind = {
    loader: "postcss-loader",
    options: { postcssOptions: { plugins: { "@tailwindcss/postcss": {} } } },
};

/** Compile a browser page or build-time renderer with the repository's TS aliases and CSS.
 * @param configuration - Entry points, target, destinations and optional HTML generation.
 * @param reactCompiler - Enable automatic client memoization for the dashboard.
 * @returns Completion after the compiler closes its resources and all files are written.
 */
export async function compile(
    configuration: Configuration,
    reactCompiler = false
): Promise<void> {
    if (configuration.output?.path)
        await mkdir(configuration.output.path, { recursive: true });
    const compiler = rspack({
        context: root,
        mode: "production",
        devtool: false,
        ...(reactCompiler
            ? {
                  cache: {
                      type: "persistent",
                      name: "dashboard",
                      buildDependencies: [
                          "package-lock.json",
                          "scripts/webBundle.ts",
                          "tsconfig.json",
                          "tailwind.config.ts",
                      ].map((file) => path.join(root, file)),
                  },
              }
            : {}),
        resolve: {
            extensions: [".ts", ".tsx", ".js", ".mjs", ".json"],
            tsConfig: path.join(root, "tsconfig.json"),
        },
        module: {
            rules: [
                {
                    test: /\.tsx?$/,
                    exclude: /node_modules/,
                    use: [
                        {
                            loader: "builtin:swc-loader",
                            options: {
                                jsc: {
                                    parser: { syntax: "typescript", tsx: true },
                                    transform: { react: { runtime: "automatic" } },
                                    target: "es2022",
                                },
                            },
                        },
                        ...(reactCompiler
                            ? [
                                  {
                                      loader: "babel-loader",
                                      options: {
                                          babelrc: false,
                                          configFile: false,
                                          parserOpts: { plugins: ["typescript", "jsx"] },
                                          plugins: ["babel-plugin-react-compiler"],
                                      },
                                  },
                              ]
                            : []),
                    ],
                },
                {
                    test: /\.css$/,
                    type: "css",
                    generator: { exportsOnly: false },
                    use: [tailwind],
                },
                { test: /\.svg$/, type: "asset/source" },
            ],
        },
        ...configuration,
    });
    await new Promise<void>((resolve, reject) => {
        compiler.run((error, stats) => {
            compiler.close((closeError) => {
                const failure = error ?? closeError;
                if (failure) reject(failure);
                else if (!stats || stats.hasErrors())
                    reject(
                        new Error(
                            stats?.toString({
                                all: false,
                                errors: true,
                                errorDetails: true,
                            }) ?? "No compilation result."
                        )
                    );
                else resolve();
            });
        });
    });
}

/** Bundle the React surface and standalone CSS embedded in a native WebView.
 * @param script - Absolute path to the React WebView entry point.
 * @param stylesheet - Standalone Tailwind stylesheet embedded alongside the script.
 * @param outdir - Directory into which the native host's named resources are written.
 */
export async function bundleBrowserEntries(
    script: string,
    stylesheet: string,
    outdir: string
) {
    await compile({
        target: "web",
        entry: { [path.parse(script).name]: [stylesheet, script] },
        output: {
            path: outdir,
            filename: "[name].js",
            cssFilename: path.basename(stylesheet),
            asyncChunks: false,
        },
        optimization: { splitChunks: false },
    });
}

/** Generate the public HTML, static resources and lazy chunks served by a Rust application.
 * @param application - Absolute path to the independent application source tree.
 * @param output - Directory served by the native web process.
 * @param dashboard - Include the dashboard install manifest, icon and client compiler.
 */
export async function bundleWebPage(
    application: string,
    output: string,
    dashboard: boolean
) {
    const shared = path.join(root, "packages/ui/src/assets");
    const files = {
        icon: path.join(shared, "rajohan.svg"),
        ...(dashboard
            ? {
                  touchIcon: path.join(shared, "rajohan-180.png"),
                  manifest: path.join(application, "src/manifest.webmanifest"),
              }
            : {}),
    };
    const parameters: Record<string, string> = {};
    const patterns = [];
    for (const [key, from] of Object.entries(files)) {
        const { name, ext } = path.parse(from);
        const hash = createHash("sha256")
            .update(await readFile(from))
            .digest("hex")
            .slice(0, 16);
        const to = `assets/${name}-${hash}${ext}`;
        parameters[key] = "/" + to;
        patterns.push({ from, to });
    }
    if (dashboard) patterns.push({ from: files.icon, to: "app-icon.svg" });
    const filename = "assets/[name]-[contenthash:16]";
    await compile(
        {
            target: "web",
            entry: { main: path.join(application, "src/browser/main.tsx") },
            output: {
                path: output,
                publicPath: "/",
                filename: filename + ".js",
                ...(dashboard ? { chunkFilename: filename + ".js" } : {}),
                cssFilename: filename + ".css",
                cssChunkFilename: filename + ".css",
            },
            optimization: dashboard
                ? {
                      minimizer: [
                          new rspack.SwcJsMinimizerRspackPlugin({
                              minimizerOptions: {
                                  mangle: false,
                                  compress: { keep_fnames: true, keep_classnames: true },
                              },
                          }),
                          new rspack.LightningCssMinimizerRspackPlugin(),
                      ],
                  }
                : {},
            plugins: [
                new rspack.CopyRspackPlugin({ patterns }),
                new rspack.HtmlRspackPlugin({
                    template: path.join(application, "src/index.html"),
                    templateParameters: parameters,
                    scriptLoading: "defer",
                }),
            ],
        },
        dashboard
    );
}
