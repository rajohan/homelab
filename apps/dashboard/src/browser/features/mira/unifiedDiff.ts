export interface DiffFile {
    path: string;
    added: number;
    removed: number;
    lines: { text: string; kind: "meta" | "context" | "hunk" | "added" | "removed" }[];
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
        if (line || i < lines.length - 1) current.lines.push({ text: line, kind });
    }
    return files;
}
