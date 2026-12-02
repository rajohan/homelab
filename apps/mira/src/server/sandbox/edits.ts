import { constants } from "node:fs";
import {
    chmod,
    lstat,
    mkdir,
    mkdtemp,
    open,
    realpath,
    rm,
    writeFile,
} from "node:fs/promises";
import path from "node:path";

import * as v from "valibot";

import { runSandboxProcess } from "./process";

const fileLimit = 262_144;
export const sandboxSpliceFileLimit = 16 * 1024 * 1024;
export const sandboxEditTreeLimit = 32 * 1024 * 1024;
const textFileErrors = {
    binary: "Edit plans support valid UTF-8 text files without binary control bytes only.",
    type: "Edit paths must be regular files and cannot traverse symlinks or special files.",
    size: "The source file exceeds the selected read limit.",
} as const;
export class SandboxTextFileError extends Error {
    readonly reason: keyof typeof textFileErrors;

    /** Classify a text read rejected by the edit protocol.
     * @param reason - Validated kind of read failure.
     */
    constructor(reason: keyof typeof textFileErrors) {
        super(textFileErrors[reason]);
        this.reason = reason;
    }
}
const digest = v.pipe(v.string(), v.regex(/^[a-f0-9]{64}$/));
export const sandboxPathSchema = v.pipe(
    v.string(),
    v.minLength(1),
    v.maxLength(240),
    v.check((value) =>
        value
            .split("/")
            .every(
                (part) =>
                    /^[A-Za-z0-9_.@()[\]$-]+$/.test(part) &&
                    ![".", "..", ".git"].includes(part.toLowerCase())
            )
    )
);
const replacement = v.strictObject({
    path: sandboxPathSchema,
    beforeSha256: v.nullable(digest),
    content: v.nullable(v.pipe(v.string(), v.maxLength(fileLimit))),
});
const position = v.pipe(
    v.number(),
    v.integer(),
    v.minValue(0),
    v.maxValue(sandboxSpliceFileLimit)
);
export const sandboxFileEditSchema = v.union([
    replacement,
    v.strictObject({
        path: sandboxPathSchema,
        beforeSha256: digest,
        splices: v.pipe(
            v.array(
                v.strictObject({
                    start: position,
                    deleteCount: position,
                    insert: v.string(),
                })
            ),
            v.minLength(1),
            v.maxLength(4096)
        ),
    }),
]);
const planSchema = v.strictObject({
    version: v.literal(1),
    commit: v.pipe(v.string(), v.regex(/^[a-f0-9]{40}$/)),
    files: v.pipe(v.array(sandboxFileEditSchema), v.minLength(1), v.maxLength(20)),
});

function validText(text: string): boolean {
    if (!text.isWellFormed()) return false;
    for (const character of text) {
        const code = character.codePointAt(0)!;
        if (code < 32 && ![9, 10, 13].includes(code)) return false;
    }
    return true;
}
/**
 * Decode exact passive UTF-8 text, preserving a BOM and refusing binary/control data.
 * @param bytes - Bytes already bounded by the caller's file or plan budget.
 * @returns Lossless decoded text; invalid UTF-8 and non-text controls fail.
 */
export function decodeSandboxText(bytes: Uint8Array): string {
    let text: string;
    try {
        text = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(bytes);
    } catch {
        throw new SandboxTextFileError("binary");
    }
    if (!validText(text)) throw new SandboxTextFileError("binary");
    return text;
}
/** Resolve a fingerprint-bound edit identically during checks and publication.
 * @param file - A validated replacement or ordered set of UTF-16 splices.
 * @param original - Complete decoded file at the exact selected commit, or null if missing.
 * @returns Exact resulting UTF-8 text, or null for an authorized deletion.
 */
export function resolveSandboxEdit(
    file: SandboxEditPlan["files"][number],
    original: string | null
): string | null {
    const fingerprint =
        original === null
            ? null
            : new Bun.CryptoHasher("sha256").update(original).digest("hex");
    if (fingerprint !== file.beforeSha256)
        throw new Error(`Original fingerprint differs for ${file.path}.`);
    let content: string | null;
    if ("splices" in file) {
        if (original === null) throw new Error("Splices require an existing file.");
        const parts: string[] = [];
        let offset = 0;
        for (const { start, deleteCount, insert } of file.splices) {
            const end = start + deleteCount;
            if (
                !sandboxTextBoundary(original, start) ||
                !sandboxTextBoundary(original, end)
            )
                throw new Error(
                    "Splice positions must be valid UTF-16 character boundaries in the original file."
                );
            parts.push(original.slice(offset, start), insert);
            offset = end;
        }
        parts.push(original.slice(offset));
        content = parts.join("");
        if (Buffer.byteLength(content) > sandboxSpliceFileLimit)
            throw new Error("The resulting text exceeds 16 MiB.");
    } else content = file.content;
    if (content === original) throw new Error(`No content change for ${file.path}.`);
    return content;
}
/** Check a UTF-16 index used to read or edit exact UTF-8 source.
 * @param text - Well-formed decoded source.
 * @param offset - Zero-based UTF-16 index, including the end of the file.
 * @returns Whether the offset is in range and falls between whole characters.
 */
export function sandboxTextBoundary(text: string, offset: number) {
    const code = text.codePointAt(offset) ?? 0;
    return (
        Number.isInteger(offset) &&
        offset >= 0 &&
        offset <= text.length &&
        (code < 0xdc_00 || code > 0xdf_ff)
    );
}

/** Read a regular UTF-8 file without traversing links.
 * @param root - Isolated checkout root.
 * @param name - Validated repository-relative path.
 * @param limit - Maximum number of bytes to read.
 * @returns File contents and Git mode, or null for an absent path.
 */
export async function readSandboxTextFile(
    root: string,
    name: string,
    limit = fileLimit
): Promise<{ text: string; mode: string } | null> {
    const parts = name.split("/");
    let parent = root;
    try {
        for (const part of parts.slice(0, -1)) {
            parent = path.join(parent, part);
            const stat = await lstat(parent);
            if (!stat.isDirectory()) throw new SandboxTextFileError("type");
        }
        const handle = await open(
            path.join(root, name),
            constants.O_RDONLY | constants.O_NOFOLLOW | constants.O_NONBLOCK
        );
        try {
            const stat = await handle.stat();
            if (!stat.isFile()) throw new SandboxTextFileError("type");
            if (stat.size > limit) throw new SandboxTextFileError("size");
            const bytes = Buffer.alloc(stat.size + 1);
            let length = 0;
            while (length < bytes.length) {
                const { bytesRead } = await handle.read(
                    bytes,
                    length,
                    bytes.length - length,
                    null
                );
                if (!bytesRead) break;
                length += bytesRead;
            }
            if (length !== stat.size || length > limit)
                throw new Error("Original file changed while reading.");
            return {
                text: decodeSandboxText(bytes.subarray(0, length)),
                mode: stat.mode & 0o100 ? "100755" : "100644",
            };
        } finally {
            await handle.close();
        }
    } catch (error) {
        if (error instanceof Error && "code" in error) {
            if (error.code === "ENOENT") return null;
            if (error.code === "ELOOP" || error.code === "ENOTDIR")
                throw new SandboxTextFileError("type");
        }
        throw error;
    }
}

/**
 * Convert reviewed text replacements into a bounded Git patch without modifying the checkout.
 * @param repository - Canonical fresh checkout; no repository scripts have run yet.
 * @param commit - Exact public base commit already verified by the harness.
 * @param bytes - Digest-verified selected JSON, bounded to one MiB.
 * @param signal - Cancellation checked before reading each selected original.
 * @param env - Isolated sandbox environment for the fixed Git diff command.
 * @param execute - Bounded command runner used for the current sandbox attempt.
 * @returns Complete patch and whether Git must allow context-free hunks on this fingerprint-verified base.
 */
export async function buildSandboxEdits(
    repository: string,
    commit: string,
    bytes: Uint8Array,
    signal: AbortSignal,
    env: Record<string, string>,
    execute = runSandboxProcess
): Promise<{ patch: string; compact: boolean }> {
    signal.throwIfAborted();
    if ((await realpath(repository)) !== repository)
        throw new Error("Invalid edit checkout directory.");
    const plan = parseSandboxEditPlan(bytes, commit);
    // Diff two private trees so Git handles line ranges, modes, empty files and missing final newlines.
    const scratch = await mkdtemp(path.join(path.dirname(repository), "edit-diff-"));
    try {
        for (const side of ["a", "b"]) await mkdir(path.join(scratch, side));
        let totalBytes = 0;
        for (const file of plan.files) {
            signal.throwIfAborted();
            const previous = await readSandboxTextFile(
                repository,
                file.path,
                sandboxSpliceFileLimit
            );
            const content = resolveSandboxEdit(file, previous?.text ?? null);
            totalBytes += Math.max(
                Buffer.byteLength(previous?.text ?? ""),
                Buffer.byteLength(content ?? "")
            );
            if (totalBytes > sandboxEditTreeLimit)
                throw new Error("Selected sources exceed 32 MiB; split the change.");
            const mode = previous?.mode === "100755" ? 0o700 : 0o600;
            for (const [side, text] of [
                ["a", previous?.text ?? null],
                ["b", content],
            ] as const) {
                if (text === null) continue;
                const target = path.join(scratch, side, file.path);
                await mkdir(path.dirname(target), { recursive: true });
                await writeFile(target, text, { flag: "wx", mode });
                if (mode === 0o700) await chmod(target, mode);
            }
        }
        const diffCommand = [
            "git",
            "-c",
            "core.autocrlf=false",
            "diff",
            "--no-index",
            "--no-prefix",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "--text",
            "--full-index",
        ];
        const options = {
            cwd: scratch,
            env,
            signal,
            timeoutMs: 30_000,
            maxBytes: 1_048_576,
        };
        const paths = ["--", "a", "b"];
        let diff = await execute([...diffCommand, ...paths], options);
        // A neighboring line in generated source can exceed the entire patch budget.
        const compact = diff.exitCode === 1 && !diff.timedOut && diff.truncated;
        if (compact)
            diff = await execute([...diffCommand, "--unified=0", ...paths], options);
        if (diff.truncated || diff.timedOut || diff.exitCode !== 1 || !diff.stdout)
            throw new Error(
                "Could not generate a complete Git patch within one MiB; split the change."
            );
        return { patch: diff.stdout, compact };
    } finally {
        await rm(scratch, { recursive: true, force: true });
    }
}

/**
 * Read selected source text and fingerprints without following links or running repository code.
 * @param repository - Canonical fresh checkout at the separately verified public commit.
 * @param commit - Exact commit recorded with the source context.
 * @param paths - At most twenty validated relative repository paths; missing files are explicit.
 * @param signal - Cancellation checked before each bounded file read.
 * @returns Bounded JSON artifact with exact text, SHA-256 and mode, marked as untrusted source context.
 */
export async function readSandboxSources(
    repository: string,
    commit: string,
    paths: string[],
    signal: AbortSignal
): Promise<string> {
    const selected = v.parse(v.pipe(v.array(sandboxPathSchema), v.maxLength(20)), paths);
    if ((await realpath(repository)) !== repository || !/^[a-f0-9]{40}$/.test(commit))
        throw new Error("Invalid source checkout or commit.");
    const files = [];
    for (const name of new Set(selected)) {
        signal.throwIfAborted();
        const file = await readSandboxTextFile(repository, name);
        files.push({
            path: name,
            content: file?.text ?? null,
            mode: file?.mode ?? null,
            sha256: file
                ? new Bun.CryptoHasher("sha256").update(file.text).digest("hex")
                : null,
        });
    }
    signal.throwIfAborted();
    const result =
        JSON.stringify({ commit, files, trust: "untrusted_repository_source" }, null, 2) +
        "\n";
    if (Buffer.byteLength(result) > 1_048_576)
        throw new Error("Selected source context exceeds one MiB; select fewer files.");
    return result;
}

export type SandboxEditPlan = v.InferOutput<typeof planSchema>;

/**
 * Validate the same bounded edit document used by sandbox checks and reviewed publication.
 * @param bytes - Exact selected immutable JSON document, up to one MiB.
 * @param commit - Expected public base commit, independently selected by the service.
 * @returns A strict plan with unique, non-overlapping paths and bounded passive replacements.
 */
export function parseSandboxEditPlan(bytes: Uint8Array, commit: string): SandboxEditPlan {
    if (bytes.length === 0 || bytes.length > 1_048_576)
        throw new Error("Invalid edit plan size.");
    const plan = v.parse(planSchema, JSON.parse(decodeSandboxText(bytes)) as unknown);
    if (plan.commit !== commit)
        throw new Error("Edit plan targets a different base commit.");
    const selected = new Set<string>();
    for (const file of plan.files) {
        if (
            selected.has(file.path) ||
            plan.files.some((other) => other.path.startsWith(`${file.path}/`))
        )
            throw new Error("Edit paths must be unique and cannot overlap.");
        selected.add(file.path);
        if ("splices" in file) {
            let end = 0,
                previousStart = -1;
            for (const splice of file.splices) {
                if (
                    splice.start <= previousStart ||
                    splice.start < end ||
                    (!splice.deleteCount && !splice.insert)
                )
                    throw new Error(
                        "Splices must be ordered, non-overlapping changes to the original."
                    );
                if (!validText(splice.insert)) throw new Error("Invalid text in splice.");
                previousStart = splice.start;
                end = splice.start + splice.deleteCount;
            }
        } else if (
            file.content !== null &&
            (!validText(file.content) || Buffer.byteLength(file.content) > fileLimit)
        )
            throw new Error("Replacement must be valid UTF-8 text up to 256 KiB.");
    }
    return plan;
}
