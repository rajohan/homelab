import type { GitPull } from "@homelab/contracts/mira";

export interface DiffFile {
    previousPath?: string | null;
    status?: string;
    incomplete?: boolean;
    path: string;
    /** Original patch for this file, without rendered line numbers or a synthetic header. */
    patch: string;
    added: number;
    removed: number;
    lines: {
        before?: number;
        after?: number;
        text: string;
        kind: "meta" | "context" | "hunk" | "added" | "removed";
    }[];
    binary: boolean;
}

function pathFromHeader(value: string) {
    return value.split("\t")[0]!.replace(/^[ab]\//u, "");
}

function readFile(path: string, patch: string): DiffFile {
    const file: DiffFile = {
        path,
        patch,
        added: 0,
        removed: 0,
        lines: [],
        binary: false,
    };
    let inHunk = false;
    let before: number | undefined;
    let after: number | undefined;
    const lines = patch.split(/\r?\n/u);
    for (let i = 0; i < lines.length; i++) {
        const line = lines[i]!;
        if (i === 0 && line.startsWith("diff --git ")) continue;
        if (!inHunk && line.startsWith("--- ") && line !== "--- /dev/null")
            file.path = pathFromHeader(line.slice(4));
        if (!inHunk && line.startsWith("+++ ") && line !== "+++ /dev/null")
            file.path = pathFromHeader(line.slice(4));
        let kind: DiffFile["lines"][number]["kind"] = "meta";
        if (line.startsWith("@@ ")) {
            inHunk = true;
            const header = /^@@ -(\d{1,10})(?:,\d+)? \+(\d{1,10})(?:,\d+)? @@/u.exec(
                line
            );
            before = header ? Number(header[1]) : undefined;
            after = header ? Number(header[2]) : undefined;
            kind = "hunk";
        } else if (inHunk && line.startsWith("+")) {
            file.added++;
            kind = "added";
        } else if (inHunk && line.startsWith("-")) {
            file.removed++;
            kind = "removed";
        } else if (inHunk && line.startsWith(" ")) kind = "context";
        if (line.startsWith("Binary files ") || line === "GIT binary patch")
            file.binary = true;
        if (line || i < lines.length - 1) {
            const row: DiffFile["lines"][number] = { text: line, kind };
            if (before !== undefined && (kind === "removed" || kind === "context"))
                row.before = before++;
            if (after !== undefined && (kind === "added" || kind === "context"))
                row.after = after++;
            file.lines.push(row);
        }
    }
    return file;
}

/** Read a bounded Git patch without interpreting paths as filesystem inputs.
 * @param text - Original UTF-8 preview including per-file Git headers.
 * @returns Per-file hunks, line counts and the exact text available for copying.
 */
export function readUnifiedDiff(text: string): DiffFile[] {
    return text
        .split(/^(?=diff --git )/mu)
        .filter((patch) => patch.startsWith("diff --git "))
        .map((patch) => {
            const end = patch.indexOf("\n");
            const header = end === -1 ? patch : patch.slice(0, end).replace(/\r$/u, "");
            return readFile(header.slice(11).split(" b/").at(-1)!, patch);
        });
}

/** Keep the path and totals reported by GitHub even when a hunk is omitted.
 * @param changes - A single page of file metadata from the pinned pull request.
 * @returns A matching preview per file, including renames and missing patches.
 */
export function readPullDiff(changes: GitPull["files"]): DiffFile[] {
    return changes.map((change) => {
        const file = readFile(change.path, change.patch ?? "");
        return {
            ...file,
            path: change.path,
            previousPath: change.previousPath,
            status: change.status,
            added: change.additions,
            removed: change.deletions,
            incomplete:
                !!change.patch &&
                (file.added !== change.additions || file.removed !== change.deletions),
        };
    });
}
