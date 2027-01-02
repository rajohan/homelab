import { readFileSync } from "node:fs";
import path from "node:path";

import { type Configuration, rspack, type Stats } from "@rspack/core";

// The Rust build supplies only these compiler inputs on stdin.
interface Inputs {
    target: "auth" | "dashboard" | "logout" | "desktop" | "preview";
    output: string;
    entry: Record<string, string | string[]>;
    parameters: Record<string, string>;
}
const { target, output, entry, parameters } = JSON.parse(
    readFileSync(0, "utf8")
) as Inputs;
const dashboard = target === "dashboard";
const logout = target === "logout";
const desktop = target === "desktop";
const preview = target === "preview";
const page = dashboard || target === "auth";
const filename = "assets/[name]-[contenthash:16]";
function files(): Configuration["output"] {
    if (page)
        return {
            publicPath: "/",
            filename: filename + ".js",
            chunkFilename: filename + ".js",
            cssFilename: filename + ".css",
            cssChunkFilename: filename + ".css",
        };
    if (desktop || preview)
        return {
            filename: "[name].js",
            cssFilename: parameters.css ?? "[name].css",
            asyncChunks: false,
        };
    return {
        filename: "[name].cjs",
        cssFilename: "[name].css",
        library: { type: "commonjs2" },
    };
}
const compiler = rspack({
    context: import.meta.dirname,
    mode: "production",
    devtool: false,
    target: logout ? "node" : "web",
    entry,
    resolve: {
        extensions: [".ts", ".tsx", ".js", ".mjs", ".json"],
        tsConfig: path.resolve("tsconfig.json"),
    },
    cache: dashboard
        ? {
              type: "persistent",
              name: "dashboard",
              buildDependencies: [
                  "bun.lock",
                  "rspack.config.ts",
                  "tsconfig.json",
                  "tailwind.config.ts",
              ].map((file) => path.resolve(file)),
          }
        : false,
    module: {
        rules: [
            // These two entry points only re-export components. Keep side effects in
            // the components that use them, including the editor's language modules.
            {
                include: [
                    path.resolve("packages/ui/src/index.ts"),
                    path.resolve("packages/ui/src/features/identity/index.ts"),
                ],
                sideEffects: false,
            },
            {
                test: /\.tsx?$/,
                exclude: /node_modules/,
                use: {
                    loader: "builtin:swc-loader",
                    options: {
                        jsc: {
                            parser: { syntax: "typescript", tsx: true },
                            transform: {
                                react: { runtime: "automatic" },
                                reactCompiler: dashboard,
                            },
                            target: "es2022",
                        },
                    },
                },
            },
            {
                test: /\.css$/,
                type: "css",
                generator: { exportsOnly: false },
                use: ["@tailwindcss/webpack"],
            },
            { test: /\.svg$/, type: "asset/source" },
            {
                test: /\.worklet\.ts$/,
                type: "asset/resource",
                generator: { filename: preview ? "[name].js" : filename + ".js" },
            },
            {
                test: /\.(wav|woff2)$/,
                type: "asset/resource",
                generator: { filename: preview ? "[name][ext]" : filename + "[ext]" },
            },
        ],
    },
    output: { path: output, ...files() },
    // Rspack measures uncompressed bytes. Dashboard starts with the shell,
    // Overview and the shared runtime. WebView hosts embed a single script.
    performance: {
        hints: "error",
        ...(dashboard && {
            maxAssetSize: 900 * 1024,
            maxEntrypointSize: 1700 * 1024,
        }),
        ...(desktop && { maxAssetSize: 360 * 1024 }),
        // The loopback gallery bundles all selected examples and both apps' styles.
        ...(preview && {
            maxAssetSize: 5 * 1024 ** 2,
            maxEntrypointSize: 5 * 1024 ** 2,
        }),
    },
    optimization: {
        // Only the HTML entry points can load additional initial scripts.
        splitChunks: page ? { chunks: "all" } : false,
        minimizer: [
            new rspack.SwcJsMinimizerRspackPlugin(
                dashboard
                    ? {
                          minimizerOptions: {
                              mangle: { keep_fnames: true, keep_classnames: true },
                              compress: { keep_fnames: true, keep_classnames: true },
                          },
                      }
                    : undefined
            ),
            new rspack.LightningCssMinimizerRspackPlugin({
                // Match Tailwind 4's browser support for logical properties and colors.
                minimizerOptions: {
                    targets: [
                        "chrome >= 111",
                        "edge >= 111",
                        "safari >= 16.4",
                        "ios_saf >= 16.4",
                        "firefox >= 128",
                    ],
                },
            }),
        ],
    },
    externals: logout ? [/^react(?:-dom)?(?:\/|$)/] : [],
    plugins: page
        ? [
              new rspack.HtmlRspackPlugin({
                  template: path.resolve("apps", target, "src/index.html"),
                  templateParameters: parameters,
                  scriptLoading: "defer",
              }),
          ]
        : [],
});
try {
    const stats = await new Promise<Stats | undefined>((resolve, reject) => {
        compiler.run((error, result) => (error ? reject(error) : resolve(result)));
    });
    if (!stats) throw new Error("Missing Rspack compilation result.");
    if (stats.hasErrors() || stats.hasWarnings())
        throw new Error(
            stats.toString({
                all: false,
                errors: true,
                warnings: true,
                errorDetails: true,
            })
        );
} finally {
    await new Promise<void>((resolve, reject) =>
        compiler.close((error) => (error ? reject(error) : resolve()))
    );
}
