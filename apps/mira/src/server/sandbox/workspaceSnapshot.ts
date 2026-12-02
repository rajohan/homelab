import { execFile } from "node:child_process";
import { promisify } from "node:util";

import * as v from "valibot";

import {
    decodeSandboxText,
    parseSandboxEditPlan,
    readSandboxTextFile,
    resolveSandboxEdit,
    type SandboxEditPlan,
    sandboxEditTreeLimit,
    sandboxPathSchema,
    sandboxSpliceFileLimit,
    SandboxTextFileError,
} from "./edits";
import { textSplices } from "./textSplices";
import { WorkspaceSnapshotError } from "./workspaceSnapshotIssue";

const exec = promisify(execFile);
const gitOptions = [
    "--no-replace-objects",
    "--literal-pathspecs",
    "-c",
    "core.hooksPath=/dev/null",
    "-c",
    "core.fsmonitor=false",
    "-c",
    "core.fileMode=true",
];
const env = {
    PATH: "/usr/local/bin:/usr/bin:/bin",
    HOME: "/nonexistent",
    GIT_CONFIG_GLOBAL: "/dev/null",
    GIT_CONFIG_NOSYSTEM: "1",
    GIT_OPTIONAL_LOCKS: "0",
    GIT_TERMINAL_PROMPT: "0",
    LC_ALL: "C",
};

/** Capture staged, unstaged, committed and new text changes relative to an exact public base.
 * @param repository - Credential-free worktree inside the isolated workspace container.
 * @param commit - Exact base commit selected for checking and publication.
 * @returns A complete, validated edit plan with original fingerprints.
 */
export async function snapshotWorkspace(
    repository: string,
    commit: string
): Promise<string> {
    if (!/^[a-f0-9]{40}$/.test(commit)) throw new WorkspaceSnapshotError("base");
    const git = async (args: string[], limit = 65_536) => {
        const result = await exec("git", [...gitOptions, ...args], {
            cwd: repository,
            env,
            encoding: "buffer",
            maxBuffer: limit,
            timeout: 15_000,
        });
        return result.stdout;
    };
    const base = await git([
        "rev-parse",
        "--verify",
        "--quiet",
        commit + "^{commit}",
    ]).catch((error: unknown) => {
        if (error instanceof Error && "code" in error && error.code === 1)
            throw new WorkspaceSnapshotError("base");
        throw error;
    });
    if (decodeSandboxText(base).trim() !== commit)
        throw new WorkspaceSnapshotError("base");
    const paths = new Set<string>();
    for (const args of [
        [
            "diff",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
            "-z",
            commit,
            "--",
        ],
        ["ls-files", "--others", "--exclude-standard", "-z"],
    ]) {
        for (const entry of decodeGitPaths(await git(args))) {
            if (!v.is(sandboxPathSchema, entry)) throw new WorkspaceSnapshotError("path");
            paths.add(entry);
            if (paths.size > 20) throw new WorkspaceSnapshotError("count");
        }
    }
    const files: SandboxEditPlan["files"] = [];
    let total = 0;
    for (const path of [...paths].toSorted()) {
        const tree = decodeGitPaths(await git(["ls-tree", "-lz", commit, "--", path]));
        let before: string | null = null;
        let originalMode: string | null = null;
        if (tree.length > 0) {
            const match = /^(100644|100755) blob ([0-9a-f]{40}) +(\d+)\t(.+)$/u.exec(
                tree[0]!
            );
            if (tree.length !== 1 || !match || match[4] !== path)
                throw new WorkspaceSnapshotError("type", path);
            if (Number(match[3]) > sandboxSpliceFileLimit)
                throw new WorkspaceSnapshotError("size", path);
            originalMode = match[1]!;
            try {
                before = decodeSandboxText(
                    await git(["cat-file", "blob", match[2]!], sandboxSpliceFileLimit)
                );
            } catch (error) {
                if (error instanceof SandboxTextFileError)
                    throw new WorkspaceSnapshotError(error.reason, path);
                throw error;
            }
        }
        const current = await readSandboxTextFile(
            repository,
            path,
            sandboxSpliceFileLimit
        ).catch((error: unknown) => {
            if (error instanceof SandboxTextFileError)
                throw new WorkspaceSnapshotError(error.reason, path);
            throw error;
        });
        if (current && current.mode !== (originalMode ?? "100644"))
            throw new WorkspaceSnapshotError("mode", path);
        const after = current?.text ?? null;
        if (before === after) continue;
        total += Math.max(
            Buffer.byteLength(before ?? ""),
            Buffer.byteLength(after ?? "")
        );
        if (total > sandboxEditTreeLimit) throw new WorkspaceSnapshotError("tree");
        const beforeSha256 =
            before === null
                ? null
                : new Bun.CryptoHasher("sha256").update(before).digest("hex");
        const change =
            before !== null && beforeSha256 !== null && after !== null
                ? { path, beforeSha256, splices: textSplices(before, after) }
                : { path, beforeSha256, content: after };
        if (resolveSandboxEdit(change, before) !== after)
            throw new Error("The changed text could not be reproduced: " + path);
        files.push(change);
    }
    if (files.length === 0) throw new WorkspaceSnapshotError("empty");
    const document = JSON.stringify({ version: 1, commit, files });
    try {
        parseSandboxEditPlan(Buffer.from(document), commit);
    } catch {
        throw new WorkspaceSnapshotError("plan");
    }
    return document;
}

function decodeGitPaths(bytes: Buffer): string[] {
    if (bytes.length === 0) return [];
    let value: string;
    try {
        value = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
        throw new WorkspaceSnapshotError("path");
    }
    if (!value.endsWith("\0")) throw new Error("Incomplete Git file list.");
    return value.slice(0, -1).split("\0");
}

if (import.meta.main) {
    try {
        process.stdout.write(
            await snapshotWorkspace("/workspace/repo", process.argv[2] ?? "")
        );
    } catch (error) {
        if (error instanceof WorkspaceSnapshotError) {
            process.stdout.write(JSON.stringify({ snapshotIssue: error.issue }));
        } else {
            process.stderr.write(
                "Could not capture the workspace as a checked text change.\n"
            );
            process.exitCode = 1;
        }
    }
}
