import type { GitPull } from "@homelab/contracts/mira";

export interface DiffFile {
    previousPath?: string | null;
    status?: string;
    incomplete?: boolean;
    path: string;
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

/** Read display metadata from a bounded unified patch, without interpreting repository paths or file content.
 * @param text - Plain UTF-8 patch preview, never a filesystem input.
 * @returns Per-file hunks and their observed line counts.
 */
export function readUnifiedDiff(text: string): DiffFile[] {
    const files: DiffFile[] = [];
    let current: DiffFile | undefined;
    let inHunk = false;
    let before: number | undefined;
    let after: number | undefined;
    const lines = text.split("\n");
    for (let i = 0; i < lines.length; i++) {
        const line = lines[i]!;
        if (line.startsWith("diff --git ")) {
            current = {
                path: line.slice(11).split(" b/").at(-1)!,
                added: 0,
                removed: 0,
                lines: [],
                binary: false,
            };
            files.push(current);
            inHunk = false;
            continue;
        }
        if (!current) continue;
        if (!inHunk && line.startsWith("--- ") && line !== "--- /dev/null")
            current.path = pathFromHeader(line.slice(4));
        if (!inHunk && line.startsWith("+++ ") && line !== "+++ /dev/null")
            current.path = pathFromHeader(line.slice(4));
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
            current.added++;
            kind = "added";
        } else if (inHunk && line.startsWith("-")) {
            current.removed++;
            kind = "removed";
        } else if (inHunk && line.startsWith(" ")) kind = "context";
        if (line.startsWith("Binary files ") || line === "GIT binary patch")
            current.binary = true;
        if (line || i < lines.length - 1) {
            const row: DiffFile["lines"][number] = { text: line, kind };
            if (before !== undefined && (kind === "removed" || kind === "context"))
                row.before = before++;
            if (after !== undefined && (kind === "added" || kind === "context"))
                row.after = after++;
            current.lines.push(row);
        }
    }
    return files;
}

/** Keep the path and totals reported by GitHub even when a hunk is omitted.
 * @param changes - A single page of file metadata from the pinned pull request.
 * @returns A matching preview per file, including renames and missing patches.
 */
export function readPullDiff(changes: GitPull["files"]): DiffFile[] {
    return changes.map((change) => {
        const parsed = change.patch
            ? readUnifiedDiff("diff --git a/patch b/patch\n" + change.patch)[0]
            : undefined;
        return {
            path: change.path,
            previousPath: change.previousPath,
            status: change.status,
            lines: parsed?.lines ?? [],
            added: change.additions,
            removed: change.deletions,
            incomplete:
                !!parsed &&
                (parsed.added !== change.additions ||
                    parsed.removed !== change.deletions),
            binary: parsed?.binary ?? false,
        };
    });
}
