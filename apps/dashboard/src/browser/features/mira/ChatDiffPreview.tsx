import { describeFile } from "@homelab/contracts/files";
import type { GitPull } from "@homelab/contracts/mira";
import { CodeBlock, CompactFilePath, InfiniteScrollTrigger, Notice } from "@homelab/ui";
import { ChevronRight } from "lucide-react";
import { useState } from "react";

import { ChatDiffLines } from "./ChatDiffLines";
import { DiffTotals } from "./DiffTotals";
import { readPullDiff, readUnifiedDiff } from "./unifiedDiff";
import { useExpandedRow } from "./useExpandedRow";

/** Display actual unified patch lines with scoped scrolling and bounded DOM size.
 * @param props - A recorded plain patch or the files on one GitHub page.
 * @returns Expandable files with additions, removals and a scrollable patch.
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
    const [visible, setVisible] = useState(32);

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
            {files.slice(0, visible).map((file, index) => {
                const open = selected === index;
                const language = describeFile({ name: file.path }).language;
                const copyable = open && !file.binary && file.lines.length > 0;
                return (
                    <CodeBlock
                        key={index + ":" + file.path}
                        language={copyable ? language : undefined}
                        copy={
                            copyable
                                ? {
                                      text: file.patch,
                                      label: `Copy ${file.incomplete || truncated ? "partial diff" : "diff"} for ${file.path}`,
                                  }
                                : undefined
                        }
                        toggle={{
                            expanded: open,
                            onToggle: (button) => toggle(index, button),
                        }}
                        header={
                            <>
                                <ChevronRight
                                    size={15}
                                    aria-hidden="true"
                                    className={open ? "shrink-0 rotate-90" : "shrink-0"}
                                />
                                <CompactFilePath
                                    path={file.path}
                                    className="flex-1 font-mono text-xs"
                                />
                                {!file.binary && !truncated && (
                                    <span className="inline-flex @max-[16rem]/code-block:ms-5 @max-[16rem]/code-block:w-full">
                                        <DiffTotals
                                            added={file.added}
                                            removed={file.removed}
                                        />
                                    </span>
                                )}
                            </>
                        }
                    >
                        {open && file.status && (
                            <p className="px-3 py-2 text-xs wrap-anywhere text-primary-300">
                                <span className="capitalize">{file.status}</span>
                                {file.previousPath && (
                                    <>
                                        {" "}
                                        from <code>{file.previousPath}</code>
                                    </>
                                )}
                            </p>
                        )}
                        {open && file.lines.length === 0 && (
                            <p className="p-3 text-xs text-primary-400">
                                {"changes" in props
                                    ? "GitHub returned no patch for this file."
                                    : "No diff lines in this preview."}
                            </p>
                        )}
                        {open && file.incomplete && (
                            <Notice tone="warning" urgent={false}>
                                Partial patch. Open the pull request for the full diff.
                            </Notice>
                        )}
                        {open && file.lines.length > 0 && (
                            <section
                                data-ui="list-body"
                                tabIndex={0}
                                className="max-h-[clamp(6rem,100dvh-14rem,50dvh)] overflow-auto overscroll-x-contain focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400"
                                aria-label={`Diff for ${file.path}`}
                            >
                                <ChatDiffLines file={file} language={language} />
                            </section>
                        )}
                    </CodeBlock>
                );
            })}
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
