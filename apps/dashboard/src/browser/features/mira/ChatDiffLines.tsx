import { describeFile } from "@homelab/contracts/files";
import { SyntaxTokens } from "@homelab/ui";

import { diffSyntax } from "./diffSyntax";
import type { DiffFile } from "./unifiedDiff";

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
    limit,
}: {
    readonly file: DiffFile;
    readonly limit: number;
}) {
    const rows = file.lines.slice(0, limit);
    const { language } = describeFile({ name: file.path });
    const tokens = diffSyntax(rows, language);
    return (
        <pre className="markdown-code-lines markdown-patch m-0 w-max min-w-full">
            <code>
                {rows.map((line, i) => {
                    const pieces = tokens.get(i);
                    return (
                        <span
                            key={i}
                            className={"block min-h-5 px-3 " + tones[line.kind]}
                        >
                            {pieces ? (
                                <>
                                    <span
                                        className={
                                            line.kind === "removed"
                                                ? "text-red-300"
                                                : "text-emerald-300"
                                        }
                                    >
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
