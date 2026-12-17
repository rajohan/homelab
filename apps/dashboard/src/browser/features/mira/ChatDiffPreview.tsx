import type { GitPull } from "@homelab/contracts/mira";
import { CompactFilePath, InfiniteScrollTrigger, Notice } from "@homelab/ui";
import { ChevronRight } from "lucide-react";
import { useRef, useState } from "react";

import { ChatDiffLines } from "./ChatDiffLines";
import { DiffTotals } from "./DiffTotals";
import { readPullDiff, readUnifiedDiff } from "./unifiedDiff";
import { useExpandedRow } from "./useExpandedRow";

/** Display actual unified patch lines with scoped scrolling and bounded DOM size.
 * @param props - A recorded plain patch or the files on one GitHub page.
 * @returns Expandable files with additions, removals and an incremental hunk preview.
 */
export function ChatDiffPreview(
    props:
        | { readonly text: string; readonly truncated: boolean }
        | { readonly changes: GitPull["files"] }
) {
    const files =
        "changes" in props ? readPullDiff(props.changes) : readUnifiedDiff(props.text);
    const truncated = "text" in props && props.truncated;
    const [selected, toggle] = useExpandedRow<number>(0);
    let added = 0,
        removed = 0;
    for (const file of files) {
        added += file.added;
        removed += file.removed;
    }
    const [limit, setLimit] = useState(180);
    const [visible, setVisible] = useState(32);
    const lineViewport = useRef<HTMLElement>(null);

    return (
        <div className="@container/diff min-w-0 space-y-2">
            {"text" in props && !truncated && files.length > 1 && (
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-primary-300">
                    <span>{files.length} files</span>
                    <DiffTotals added={added} removed={removed} />
                </div>
            )}
            {truncated && (
                <p className="text-sm text-primary-300">
                    Showing the beginning of the patch. Download it for all changes.
                </p>
            )}
            {files.slice(0, visible).map((file, index) => (
                <section
                    key={index + ":" + file.path}
                    className="min-w-0 scroll-my-2 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                >
                    <button
                        type="button"
                        aria-expanded={selected === index}
                        onClick={(event) => {
                            toggle(index, event.currentTarget);
                            setLimit(180);
                        }}
                        className="flex w-full cursor-pointer items-center gap-2 bg-surface-heading px-3 py-2 text-left text-sm hover:bg-primary-800 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400"
                    >
                        <ChevronRight
                            size={15}
                            aria-hidden="true"
                            className={
                                selected === index ? "shrink-0 rotate-90" : "shrink-0"
                            }
                        />
                        <CompactFilePath path={file.path} className="flex-1 font-mono" />
                        {!file.binary && !truncated && (
                            <DiffTotals added={file.added} removed={file.removed} />
                        )}
                    </button>
                    {selected === index && file.status && (
                        <p className="border-t border-white/5 px-3 py-2 text-xs wrap-anywhere text-primary-300">
                            <span className="capitalize">{file.status}</span>
                            {file.previousPath && (
                                <>
                                    {" "}
                                    from <code>{file.previousPath}</code>
                                </>
                            )}
                        </p>
                    )}
                    {selected === index && file.lines.length === 0 && (
                        <p className="border-t border-white/5 p-3 text-xs text-primary-400">
                            {"changes" in props
                                ? "GitHub returned no patch for this file."
                                : "No diff lines in this preview."}
                        </p>
                    )}
                    {selected === index && file.incomplete && (
                        <Notice tone="warning" urgent={false}>
                            Partial patch. Open the pull request for the full diff.
                        </Notice>
                    )}
                    {selected === index && file.lines.length > 0 && (
                        <section
                            ref={lineViewport}
                            tabIndex={0}
                            className="max-h-[clamp(6rem,100dvh-14rem,50dvh)] overflow-auto focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400"
                            aria-label={`Diff for ${file.path}`}
                        >
                            <ChatDiffLines file={file} limit={limit} />
                            <InfiniteScrollTrigger
                                rootRef={lineViewport}
                                itemCount={limit}
                                hasMore={file.lines.length > limit}
                                loading={false}
                                onLoadMore={() => setLimit((n) => n + 180)}
                                loadingLabel="Loading more lines…"
                            />
                        </section>
                    )}
                </section>
            ))}
            <InfiniteScrollTrigger
                itemCount={visible}
                hasMore={files.length > visible}
                loading={false}
                onLoadMore={() => setVisible((n) => n + 32)}
                loadingLabel="Loading more files…"
            />
        </div>
    );
}
