import { SyntaxTokens } from "@homelab/ui";

import { diffSyntax } from "./diffSyntax";
import type { DiffFile } from "./unifiedDiff";

const markers = { removed: "text-red-300", added: "text-emerald-300", context: "" };

const tones = {
    context: "",
    meta: "text-primary-400",
    hunk: "bg-primary-800 text-accent-300",
    added: "bg-emerald-950/65",
    removed: "bg-red-950/55",
};

/** Keep patch markers separate from the syntax of the original and changed source.
 * @returns Visible patch rows, with neutral metadata and tinted additions and deletions.
 */
export function ChatDiffLines({
    file,
    language,
    limit,
}: {
    readonly file: DiffFile;
    readonly language: string;
    readonly limit: number;
}) {
    const rows = file.lines.slice(0, limit);
    const tokens = diffSyntax(rows, language);
    let largest = 10;
    for (const row of rows) largest = Math.max(largest, row.before ?? 0, row.after ?? 0);
    const width = String(largest).length + "ch";
    return (
        <pre className="markdown-code-lines markdown-patch m-0 w-max min-w-full">
            <code>
                {rows.map((line, i) => {
                    const pieces = tokens.get(i);
                    return (
                        <span
                            key={i}
                            className={"block min-h-5 px-2 " + tones[line.kind]}
                        >
                            {line.kind !== "meta" && line.kind !== "hunk" && (
                                <span
                                    aria-hidden="true"
                                    className="mr-2 inline-flex gap-1.5 border-r border-white/10 pr-2 text-right align-baseline text-[0.7rem] text-primary-400 tabular-nums select-none"
                                >
                                    <span style={{ width }}>{line.before}</span>
                                    <span style={{ width }}>{line.after}</span>
                                </span>
                            )}
                            {pieces && line.kind !== "meta" && line.kind !== "hunk" ? (
                                <>
                                    <span className={markers[line.kind]}>
                                        {line.text[0]}
                                    </span>
                                    <SyntaxTokens tokens={pieces} language={language} />
                                </>
                            ) : (
                                line.text
                            )}
                        </span>
                    );
                })}
            </code>
        </pre>
    );
}
