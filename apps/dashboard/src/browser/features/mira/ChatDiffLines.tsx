import { SyntaxTokens, Virtualizer } from "@homelab/ui";
import { useLayoutEffect, useRef } from "react";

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
}: {
    readonly file: DiffFile;
    readonly language: string;
}) {
    const listRef = useRef<HTMLPreElement>(null);
    const rows = file.lines;
    const tokens = diffSyntax(rows, language);
    // Keep small patches selectable. Four lines approximate one measured list row.
    const groupSize = rows.length <= 180 ? Math.max(rows.length, 1) : 4;
    const count = Math.ceil(rows.length / groupSize);
    // Remember actual overflow, including the gutter, tabs and wide glyphs.
    // A shorter group must not clamp scrollLeft when a wide row scrolls out.
    useLayoutEffect(() => {
        const pre = listRef.current;
        const viewport = pre?.parentElement;
        if (!pre || !viewport || count <= 1) return;
        let widest = 0;
        const observer = new ResizeObserver(() => {
            const width = pre.scrollWidth;
            if (width <= viewport.clientWidth || width <= widest) return;
            widest = width;
            pre.style.minWidth = `max(100%, ${width}px)`;
        });
        observer.observe(pre);
        observer.observe(viewport);
        return () => {
            observer.disconnect();
            pre.style.removeProperty("min-width");
        };
    }, [count, file.patch]);
    let largest = 10;
    for (const row of rows) largest = Math.max(largest, row.before ?? 0, row.after ?? 0);
    const width = String(largest).length + "ch";
    function group(index: number) {
        const start = index * groupSize;
        return rows.slice(start, start + groupSize).map((line, offset) => {
            const i = start + offset;
            const pieces = tokens.get(i);
            return (
                <span key={i} className={"block min-h-5 px-2 " + tones[line.kind]}>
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
                            <span className={markers[line.kind]}>{line.text[0]}</span>
                            <SyntaxTokens tokens={pieces} language={language} />
                        </>
                    ) : (
                        line.text
                    )}
                </span>
            );
        });
    }
    return (
        <Virtualizer count={count} getKey={String} listRef={listRef}>
            {({ items, before, after, measureElement }) => (
                <pre
                    ref={listRef}
                    style={{ paddingTop: before, paddingBottom: after }}
                    className="markdown-code-lines markdown-patch m-0 w-max min-w-full"
                >
                    <code>
                        {items.map(({ key, index }) => (
                            <span
                                className="block"
                                key={key}
                                data-index={index}
                                ref={measureElement}
                            >
                                {group(index)}
                            </span>
                        ))}
                    </code>
                </pre>
            )}
        </Virtualizer>
    );
}
