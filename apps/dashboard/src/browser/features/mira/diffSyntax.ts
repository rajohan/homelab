import { markdownCodeTokens, type SyntaxToken } from "@homelab/ui";

import type { DiffFile } from "./unifiedDiff";

/** Highlight both versions of each visible hunk so multiline tokens survive a change.
 * @param rows - Patch lines including their original markers.
 * @param language - Source language of the target file.
 * @returns Highlight tokens indexed by patch row, excluding hunk headers and markers.
 */
export function diffSyntax(rows: DiffFile["lines"], language: string) {
    const result = new Map<number, SyntaxToken[]>();
    let before: number[] = [];
    let after: number[] = [];
    function paint(indices: number[]) {
        if (indices.length === 0) return;
        const code = indices.map((i) => rows[i]!.text.slice(1)).join("\n");
        let line = 0;
        const tokens: SyntaxToken[][] = indices.map(() => []);
        for (const token of markdownCodeTokens(code, language)) {
            let offset = token.offset;
            for (const [i, text] of token.text.split("\n").entries()) {
                if (i) {
                    line++;
                    offset++;
                }
                if (text) tokens[line]!.push({ text, kind: token.kind, offset });
                offset += text.length;
            }
        }
        for (const [i, row] of indices.entries()) result.set(row, tokens[i]!);
    }
    for (const [i, row] of rows.entries()) {
        if (row.kind === "hunk") {
            paint(before);
            paint(after);
            before = [];
            after = [];
        }
        if (row.kind === "removed" || row.kind === "context") before.push(i);
        if (row.kind === "added" || row.kind === "context") after.push(i);
    }
    paint(before);
    paint(after);
    return result;
}
