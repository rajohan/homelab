import { execFileSync } from "node:child_process";
import { readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import { argv, env, execPath } from "node:process";
import { URL } from "node:url";

import addFormats from "ajv-formats";
import Ajv2020 from "ajv/dist/2020.js";
import { _, Name } from "ajv/dist/compile/codegen/index.js";
import standaloneCode from "ajv/dist/standalone/index.js";

const [catalog, destination, scheduleFile] = argv.slice(2);
if (!catalog || !destination)
    throw new Error("Expected transport catalog and build directory.");
const document: unknown = JSON.parse(await readFile(catalog, "utf8"));
if (!Array.isArray(document)) throw new Error("Expected a transport catalog array.");
const operations: unknown[] = document;

function whatwgUrl(value: string): boolean {
    try {
        return Boolean(new URL(value));
    } catch {
        return false;
    }
}

function httpUrlWithoutCredentials(value: string): boolean {
    try {
        const url = new URL(value);
        return (
            (url.protocol === "https:" || url.protocol === "http:") &&
            !url.username &&
            !url.password
        );
    } catch {
        return false;
    }
}
const customFormats = {
    "whatwg-url": whatwgUrl,
    "http-url-no-credentials": httpUrlWithoutCredentials,
};
const compiler = new Ajv2020({
    code: { source: true, esm: false, formats: new Name("httpFormats") },
    ownProperties: true,
    // Browser contracts expose boolean type guards. Each caller supplies the
    // operator-facing error, so omit Ajv's per-branch diagnostic strings.
    messages: false,
});
addFormats(compiler);
// tsType names a library-owned protocol type for the TypeScript emitter.
compiler.addVocabulary(["tsType"]);
// Schemars emits Rust integer widths as numeric formats. The JSON parser
// represents 64-bit integers at the precision available to all JS consumers.
function integerFormats() {
    const widths: Record<string, [number, number]> = {
        uint: [0, 2 ** 64 - 1],
        uint8: [0, 255],
        uint16: [0, 65_535],
        uint32: [0, 2 ** 32 - 1],
        uint64: [0, 2 ** 64 - 1],
        int8: [-128, 127],
        int16: [-32_768, 32_767],
    };
    return Object.fromEntries(
        Object.entries(widths).map(
            ([format, [minimum, maximum]]) =>
                [
                    format,
                    {
                        type: "number" as const,
                        validate: (value: number) =>
                            Number.isInteger(value) &&
                            value >= minimum &&
                            value <= maximum,
                    },
                ] as const
        )
    );
}
for (const [name, format] of Object.entries(integerFormats()))
    compiler.addFormat(name, format);
compiler.addKeyword({
    keyword: "x-minUtf16Length",
    type: "string",
    schemaType: "number",
    code(context) {
        context.fail(_`${context.data}.length < ${context.schemaCode}`);
    },
});
for (const [format, check] of Object.entries(customFormats))
    compiler.addFormat(format, check);
compiler.addKeyword({
    keyword: "x-maxUtf16Length",
    type: "string",
    schemaType: "number",
    code(context) {
        context.fail(_`${context.data}.length > ${context.schemaCode}`);
    },
});
compiler.addKeyword({
    keyword: "x-uniqueBy",
    type: "array",
    schemaType: "string",
    metaSchema: { const: "id" },
    code(context) {
        context.fail(
            _`new Set(${context.data}.map(item => item?.id)).size !== ${context.data}.length`
        );
    },
});
compiler.addKeyword({
    keyword: "x-maxPixelArea",
    type: "object",
    schemaType: "number",
    code(context) {
        context.fail(
            _`${context.data}.width * ${context.data}.height > ${context.schemaCode}`
        );
    },
});

const guards = new Map<string, string>();
const validators: string[] = [];
const validatorNames = new Map<string, string>();
const descriptors = [];
const declarations = ['import type { HttpContracts } from "./http";'];
function upper(name: string): string {
    return name.charAt(0).toUpperCase() + name.slice(1);
}
// Ajv embeds whole schemas in the browser. Keep descriptions in the source
// contracts, but omit them from boolean guards. Never walk literal data.
function omitDescriptions(schema: unknown) {
    if (!schema || typeof schema !== "object") return;
    if ("description" in schema && typeof schema.description === "string")
        Reflect.deleteProperty(schema, "description");
    for (const [key, child] of Object.entries(schema)) {
        if (
            ["properties", "patternProperties", "$defs", "dependentSchemas"].includes(key)
        ) {
            for (const entry of Object.values(child as object)) omitDescriptions(entry);
        } else if (["oneOf", "allOf", "anyOf", "prefixItems"].includes(key)) {
            for (const entry of child as unknown[]) omitDescriptions(entry);
        } else if (
            ["items", "additionalProperties", "not", "if", "then", "else"].includes(key)
        )
            omitDescriptions(child);
    }
}
function register(guard: string, id: string, schema: unknown) {
    if (guards.has(guard)) throw new Error("Duplicate transport validator " + guard);
    if (
        typeof schema !== "boolean" &&
        (schema === null || typeof schema !== "object" || Array.isArray(schema))
    )
        throw new Error("Invalid schema for " + id);
    omitDescriptions(schema);
    const schemaKey = JSON.stringify(schema);
    let symbol = validatorNames.get(schemaKey);
    if (symbol === undefined) {
        compiler.addSchema(schema, id);
        symbol = "validator" + validators.length;
        validatorNames.set(schemaKey, symbol);
        // Ajv annotates each function after declaration. Keep these writes local
        // so a browser bundle can discard validators outside its entry points.
        const code = standaloneCode(compiler, { check: id });
        validators.push(
            "const " +
                symbol +
                " = /*#__PURE__*/ (() => {const exports = {};\n" +
                code +
                "\nreturn exports.check;})();"
        );
    }
    guards.set(guard, symbol);
}
if (scheduleFile) {
    const schema: unknown = JSON.parse(await readFile(scheduleFile, "utf8"));
    register("checkScheduleConfiguration", "urn:homelab:ops:schedule", schema);
    declarations.push(
        'import type { ToolContracts } from "./tools";',
        'export declare function checkScheduleConfiguration(value: unknown): value is ToolContracts["ops_schedules_update"]["input"]["schedule"];'
    );
}
for (const operation of operations) {
    if (
        !operation ||
        typeof operation !== "object" ||
        !("name" in operation) ||
        typeof operation.name !== "string"
    )
        throw new Error("Invalid transport entry.");
    const { name } = operation;
    if (!/^[a-zA-Z][a-zA-Z0-9_]*$/u.test(name))
        throw new Error("Invalid transport name.");
    const fields = ["name: " + JSON.stringify(name)];
    const types = ["readonly name: " + JSON.stringify(name)];
    const slots: [string, unknown][] = Object.entries(operation);
    for (const [key, schema] of slots) {
        if (!key.endsWith("Schema")) continue;
        const direction = key.slice(0, -"Schema".length);
        if (!/^[a-z][a-zA-Z0-9]*$/u.test(direction))
            throw new Error("Invalid schema slot " + key);
        if (schema === undefined || schema === null) continue;
        const guard = `check${upper(name)}${upper(direction)}`;
        register(guard, `urn:homelab:transport:${name}:${direction}`, schema);
        const field = "check" + upper(direction);
        fields.push(field + ": " + guard);
        types.push("readonly " + field + ": typeof " + guard);
        declarations.push(
            `export declare function ${guard}(value: unknown): value is HttpContracts[${JSON.stringify(name)}][${JSON.stringify(direction)}];`
        );
    }
    descriptors.push("export const " + name + " = {" + fields.join(",") + "};");
    declarations.push("export declare const " + name + ": {" + types.join(";") + "};");
}
const custom = Object.entries(customFormats).map(
    ([key, fn]) => JSON.stringify(key) + ":" + fn.toString()
);
const source =
    `import { fullFormats } from "ajv-formats/dist/formats.js";
const httpFormats = {...fullFormats,...(${integerFormats.toString()})(),${custom.join(",")}};
` +
    validators.join("\n") +
    "\n" +
    [...guards]
        .map(([name, symbol]) => "export const " + name + " = " + symbol + ";")
        .join("\n") +
    "\n" +
    descriptors.join("\n");
// The scratch directory belongs to xtask and can be outside the checkout.
const entry = path.join(destination, "http-validator-entry.js");
await writeFile(entry, source);
const javascript = path.join(destination, "httpValidators.js");
const banner = "// Generated by cargo xtask-build contracts.";
execFileSync(
    execPath,
    [
        "build",
        entry,
        "--target=browser",
        "--format=esm",
        "--minify-whitespace",
        "--emit-dce-annotations",
        "--banner=" + banner,
        "--outfile=" + javascript,
    ],
    {
        env: { ...env, NODE_PATH: env.NODE_PATH || path.resolve("node_modules") },
        stdio: ["ignore", "ignore", "inherit"],
    }
);
await writeFile(
    path.join(destination, "httpValidators.d.ts"),
    execFileSync(
        execPath,
        [
            "fmt",
            "--no-script",
            "--stdin-filepath",
            "packages/contracts/src/generated/httpValidators.d.ts",
        ],
        {
            input: banner + "\n" + declarations.join("\n") + "\n",
        }
    )
);
