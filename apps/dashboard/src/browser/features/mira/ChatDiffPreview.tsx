import { CompactFilePath, InfiniteScrollTrigger } from "@homelab/ui";
import { ChevronRight } from "lucide-react";
import { useRef, useState } from "react";

import { ChatDiffLines } from "./ChatDiffLines";
import { readUnifiedDiff } from "./unifiedDiff";

/** Display actual unified patch lines with scoped scrolling and bounded DOM size.
 * @returns Expandable files with additions, removals and an incremental hunk preview.
 */
export function ChatDiffPreview({
    text,
    truncated,
}: {
    readonly text: string;
    readonly truncated: boolean;
}) {
    const files = readUnifiedDiff(text);
    const [selected, setSelected] = useState<number | null>(0);
    const [limit, setLimit] = useState(180);
    const [visible, setVisible] = useState(32);
    const lineViewport = useRef<HTMLElement>(null);
    return (
        <div className="space-y-2">
            {truncated && (
                <p className="text-sm text-primary-300">
                    Showing the beginning of the patch. Download it for all changes.
                </p>
            )}
            {files.slice(0, visible).map((file, index) => (
                <section
                    key={index + ":" + file.path}
                    className="min-w-0 overflow-hidden rounded-lg border border-primary-700 bg-surface-card"
                >
                    <button
                        type="button"
                        aria-expanded={selected === index}
                        onClick={() => {
                            setSelected(selected === index ? null : index);
                            setLimit(180);
                        }}
                        className="flex w-full cursor-pointer items-center gap-2 bg-surface-heading px-3 py-2 text-left text-sm hover:bg-primary-800"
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
                            <span className="shrink-0 font-mono text-xs tabular-nums">
                                <span className="text-emerald-300">+{file.added}</span>{" "}
                                <span className="text-red-300">−{file.removed}</span>
                            </span>
                        )}
                    </button>
                    {selected === index && (
                        <section
                            ref={lineViewport}
                            className="max-h-[50dvh] overflow-auto"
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
