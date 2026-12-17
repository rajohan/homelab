import { readFileSync } from "node:fs";
import path from "node:path";

import { type Configuration, rspack, type Stats } from "@rspack/core";

// The Rust build supplies only these compiler inputs on stdin.
interface Inputs {
    target: "auth" | "dashboard" | "logout" | "desktop";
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
    if (desktop)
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
const chunks: Configuration["optimization"] = page ? {} : { splitChunks: false };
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
                test: /\.wav$/,
                type: "asset/resource",
                generator: { filename: filename + "[ext]" },
            },
        ],
    },
    output: { path: output, ...files() },
    optimization: dashboard
        ? {
              minimizer: [
                  new rspack.SwcJsMinimizerRspackPlugin({
                      minimizerOptions: {
                          mangle: { keep_fnames: true, keep_classnames: true },
                          compress: { keep_fnames: true, keep_classnames: true },
                      },
                  }),
                  new rspack.LightningCssMinimizerRspackPlugin(),
              ],
          }
        : chunks,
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
    if (stats.hasErrors())
        throw new Error(stats.toString({ all: false, errors: true, errorDetails: true }));
} finally {
    await new Promise<void>((resolve, reject) =>
        compiler.close((error) => (error ? reject(error) : resolve()))
    );
}
