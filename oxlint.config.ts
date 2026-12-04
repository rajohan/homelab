import effects from "eslint-plugin-react-you-might-not-need-an-effect";
import { defineConfig, type OxlintOverride } from "oxlint";
import eslint from "oxlint-config-presets/@eslint/recommended.json" with { type: "json" };
import typescript from "oxlint-config-presets/@typescript-eslint/recommended-type-checked.json" with { type: "json" };
import imports from "oxlint-config-presets/import/recommended.json" with { type: "json" };
import jest from "oxlint-config-presets/jest/recommended.json" with { type: "json" };
import jsdoc from "oxlint-config-presets/jsdoc/recommended-typescript-error.json" with { type: "json" };
import a11y from "oxlint-config-presets/jsx-a11y/recommended.json" with { type: "json" };
import node from "oxlint-config-presets/n/recommended-module.json" with { type: "json" };
import promise from "oxlint-config-presets/promise/recommended.json" with { type: "json" };
import hooks from "oxlint-config-presets/react-hooks/recommended.json" with { type: "json" };
import refresh from "oxlint-config-presets/react-refresh/recommended.json" with { type: "json" };
import jsxRuntime from "oxlint-config-presets/react/jsx-runtime.json" with { type: "json" };
import react from "oxlint-config-presets/react/recommended.json" with { type: "json" };
import unicorn from "oxlint-config-presets/unicorn/recommended.json" with { type: "json" };
import tailwind from "oxlint-tailwindcss/config";

import manifest from "./package.json" with { type: "json" };

const browser = [
    "apps/dashboard/src/browser/**/*.{ts,tsx}",
    "apps/auth/src/browser/**/*.{ts,tsx}",
    "packages/ui/src/**/*.{ts,tsx}",
];
const shared = ["packages/contracts/src/**/*.ts", "packages/markdown/src/**/*.ts"];
const device = "apps/mira/native/windows/device/**/*.{ts,tsx}";
const server = [
    "apps/auth/src/**/*.{ts,tsx}",
    "apps/dashboard/src/**/*.{ts,tsx}",
    device,
];
const tests = ["**/*.test.{ts,tsx}", "tests/**/*.ts"];
const tooling = ["scripts/**/*.ts", "*.config.ts"];
const apps = ["**/apps/**", "@homelab/auth", "@homelab/dashboard"];
const runtimes = [
    "@homelab/mira",
    "@homelab/mira/*",
    "bun",
    "bun:*",
    "node:*",
    "effect",
    "effect/*",
    "@trpc/server",
    "@trpc/server/*",
    "@simplewebauthn/server",
    "@simplewebauthn/server/*",
    "drizzle-orm",
    "drizzle-orm/*",
];
const globals = ["Bun", "Buffer", "Deno", "process"];
const reactCompiler = {
    name: "react",
    importNames: ["memo", "useMemo", "useCallback"],
    message: "React Compiler owns memoization.",
};
type Rules = NonNullable<OxlintOverride["rules"]>;
function importsRule(group: string[], message: string): Rules {
    return {
        "no-restricted-imports": [
            "error",
            { paths: [reactCompiler], patterns: [{ group, message }] },
        ],
    };
}
function globalsRule(names: string[]): Rules {
    return {
        "no-restricted-globals": ["error", { checkGlobalObject: true, globals: names }],
    };
}
// Keep the upstream JSDoc checks on the plugin that also supplies our public API checks.
const documentation = Object.fromEntries(
    Object.entries(jsdoc.rules ?? {}).map(([name, value]) => [
        name.replace("jsdoc/", "jsdoc-js/"),
        value,
    ])
);
const effectRules = (effects.configs.strict as { rules: Rules }).rules;
export default defineConfig({
    extends: [
        eslint,
        // Keep core checks active in .ts files as well as the type-aware rules.
        { rules: typescript.rules ?? {} },
        imports,
        unicorn,
        react,
        jsxRuntime,
        hooks,
        refresh,
        a11y,
        jest,
        node,
        promise,
    ],
    categories: { correctness: "error" },
    ignorePatterns: [
        "**/coverage/**",
        "**/target/**",
        "**/.cache/**",
        "**/dist/**",
        "**/node_modules/**",
        "**/*.log",
        "**/*.tsbuildinfo",
        ".git/**",
        ".vscode/**",
    ],
    plugins: [
        "import",
        "jest",
        "jsx-a11y",
        "node",
        "oxc",
        "promise",
        "react",
        "react-perf",
        "typescript",
        "unicorn",
    ],
    jsPlugins: [
        { name: "documentation", specifier: "./scripts/lint/documentation.ts" },
        { name: "jsdoc-js", specifier: "eslint-plugin-jsdoc" },
        "eslint-plugin-react-you-might-not-need-an-effect",
        "oxlint-tailwindcss",
    ],
    options: { typeAware: true, typeCheck: true, reportUnusedDisableDirectives: "error" },
    settings: {
        react: { version: manifest.dependencies.react },
        tailwindcss: { entryPoint: "apps/dashboard/src/styles.css" },
    },
    rules: {
        ...documentation,
        "unicorn/filename-case": [
            "error",
            { cases: { camelCase: true, pascalCase: true } },
        ],
        "unicorn/max-nested-calls": ["error", { max: 6 }],
        "unicorn/no-null": "off",
        "unicorn/no-useless-undefined": ["error", { checkArguments: false }],
        "unicorn/number-literal-case": "off",
        "react/unsupported-syntax": "error",
        "jsx-a11y/no-noninteractive-tabindex": [
            "error",
            { roles: ["log", "region", "tabpanel"], tags: ["section"] },
        ],
        "jsdoc-js/no-blank-blocks": "error",
        "jsdoc-js/require-param": [
            "error",
            {
                checkDestructured: false,
                checkDestructuredRoots: false,
                contexts: [
                    ":matches(FunctionDeclaration, ArrowFunctionExpression, FunctionExpression):not([params.0.typeAnnotation.typeAnnotation.type='TSTypeReference']):not(VariableDeclarator[id.typeAnnotation] > *)",
                ],
            },
        ],
        "jsdoc-js/require-throws-description": "error",
        "jsdoc-js/require-yields-description": "error",
        "documentation/exported": [
            "error",
            {
                enableFixer: false,
                publicOnly: { esm: true, cjs: false, window: false },
                checkGetters: true,
                checkSetters: true,
                require: {
                    FunctionDeclaration: true,
                    ArrowFunctionExpression: true,
                    FunctionExpression: true,
                    MethodDefinition: false,
                },
            },
        ],
        "documentation/methods": [
            "error",
            {
                enableFixer: false,
                checkGetters: true,
                checkSetters: true,
                contexts: [
                    'MethodDefinition:not([accessibility="private"]):not([accessibility="protected"]):not([key.type="PrivateIdentifier"]) > FunctionExpression',
                    'PropertyDefinition:not([accessibility="private"]):not([accessibility="protected"]):not([key.type="PrivateIdentifier"]) > :matches(ArrowFunctionExpression, FunctionExpression)',
                    "TSMethodSignature",
                ],
                require: { FunctionDeclaration: false },
            },
        ],
        "documentation/description": "error",
        eqeqeq: "error",
        "typescript/consistent-type-imports": "error",
        "import/no-cycle": "error",
        "react/no-multi-comp": "error",
    },
    overrides: [
        {
            files: [
                ...tooling,
                "apps/auth/buildFrontend.ts",
                "apps/auth/src/presentation/**/*.{ts,tsx}",
                device,
            ],
            env: { node: true },
        },
        { files: [...browser, ...shared], env: { browser: true } },
        {
            files: browser,
            excludeFiles: tests,
            rules: {
                ...effectRules,
                ...tailwind().rules,
                // Oxfmt owns class order; dynamic classes and literal colors are supported.
                "tailwindcss/enforce-sort-order": "off",
                "tailwindcss/no-dynamic-classes": "off",
                "tailwindcss/no-hardcoded-colors": "off",
                "tailwindcss/prefer-scale-token": ["error", { step: 0.25 }],
                "tailwindcss/no-unknown-classes": [
                    "error",
                    { ignorePrefixes: ["language-"] },
                ],
                ...globalsRule(globals),
                "no-restricted-imports": [
                    "error",
                    {
                        paths: [reactCompiler],
                        patterns: [
                            {
                                group: [
                                    ...runtimes,
                                    "**/scripts/**",
                                    "**/server/**",
                                    "!**/server/api/router",
                                    "**/http",
                                    "**/http.ts",
                                    "**/system",
                                    "**/system.ts",
                                ],
                                message: "Browser code must not import server modules.",
                            },
                            {
                                group: ["**/api", "**/api.ts", "**/server/api/router"],
                                allowTypeImports: true,
                                message: "Only erased types may cross this boundary.",
                            },
                        ],
                    },
                ],
            },
        },
        {
            files: ["packages/ui/src/**/*.{ts,tsx}"],
            excludeFiles: tests,
            rules: importsRule(
                [...apps, ...runtimes],
                "Shared UI must remain browser-safe and independent of applications."
            ),
        },
        {
            files: ["packages/ui/src/components/**/*.{ts,tsx}"],
            excludeFiles: tests,
            rules: importsRule(
                [
                    ...apps,
                    ...runtimes,
                    "**/features/**",
                    "@homelab/ui/identity",
                    "@homelab/ui/identity/*",
                ],
                "Generic UI must not import features or application internals."
            ),
        },
        {
            files: ["packages/contracts/src/**/*.{ts,tsx}"],
            excludeFiles: tests,
            rules: {
                ...globalsRule([...globals, "document", "navigator", "window"]),
                ...importsRule(
                    [
                        ...apps,
                        ...runtimes,
                        "@homelab/ui",
                        "react",
                        "react-dom",
                        "react-dom/*",
                    ],
                    "Contracts must be independent of the UI and application runtime."
                ),
            },
        },
        {
            files: ["packages/**/*.test.{ts,tsx}"],
            rules: importsRule(
                apps,
                "Shared package tests must not depend on application internals."
            ),
        },
        {
            files: server,
            excludeFiles: [...browser, ...tests],
            rules: {
                "no-console": "error",
                ...importsRule(
                    [
                        "**/browser/**",
                        "**/scripts/**",
                        "@homelab/ui",
                        "**/app",
                        "**/app.tsx",
                        "**/main.tsx",
                        "**/client",
                        "**/client.ts",
                        "!@modelcontextprotocol/client",
                    ],
                    "Server modules must not depend on browser components or scripts."
                ),
            },
        },
        {
            files: server,
            excludeFiles: [
                ...browser,
                ...tests,
                "apps/mira/native/windows/device/environment.ts",
            ],
            rules: {
                "no-restricted-properties": [
                    "error",
                    ...["process", "Bun", "Deno"].map((object) => ({
                        object,
                        property: "env",
                        message: "Use the typed environment module.",
                    })),
                ],
            },
        },
        {
            files: ["apps/auth/src/**/*.{ts,tsx}"],
            excludeFiles: ["apps/auth/src/browser/**/*.{ts,tsx}"],
            rules: importsRule(
                [
                    "@homelab/dashboard",
                    "**/dashboard/**",
                    "**/scripts/**",
                    "**/openclaw/**",
                    "@homelab/mira",
                    "**/mira/**",
                    "**/browser/**",
                    "@homelab/ui",
                ],
                "Auth must remain independent of the dashboard and administrative integrations."
            ),
        },
        {
            files: tooling,
            excludeFiles: ["scripts/devIdentity.ts"],
            rules: importsRule(
                [...apps, "@homelab/ui"],
                "Repository tooling must not execute application internals."
            ),
        },
    ],
});
