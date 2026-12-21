import { httpOperations } from "@homelab/contracts/generated/http";
import { InfiniteScrollTrigger, Notice } from "@homelab/ui";
import { Paperclip } from "lucide-react";
import { useState } from "react";

import { AttachmentFileActions } from "./AttachmentFileActions";
import type { ReadableFile } from "./attachmentUrl";

const batch = 8;

function readable(file: ReadableFile) {
    return (
        !file.mail ||
        (file.bytes > 0 && file.bytes <= httpOperations.mailAttachment.maxBytes)
    );
}

/** Keep a long group of attachments within the message while preserving preview navigation.
 * @param props - Files in message order, their presentation and the inspector opener.
 * @returns A compact list with its own scroll area for large groups. Reviews show every file.
 */
export function AttachmentList({
    files,
    onOpen,
    layout,
    records,
}: {
    readonly files: readonly ReadableFile[];
    readonly onOpen: (file: ReadableFile, available: readonly ReadableFile[]) => void;
    readonly layout: "chat" | "mail" | "review" | "job";
    readonly records?: readonly { id: string; name: string }[] | undefined;
}) {
    const [visible, setVisible] = useState(batch);
    const available = files.filter((file) => readable(file));
    // The approval dialog shows every outgoing filename without an inner scroller.
    const grouped = files.length > 3 && layout !== "review";
    const compact = layout === "chat" || (grouped && layout === "mail");
    const more = grouped && visible < files.length;
    let grid = "grid grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))]";
    if (compact) grid = "grid grid-cols-[repeat(auto-fit,minmax(min(100%,15rem),1fr))]";
    if (layout === "job") grid = "divide-y divide-primary-700";
    let item = "rounded-xl border border-white/10 bg-white/5 p-1";
    if (layout === "job") item = "py-1 first:pt-0 last:pb-0";
    if (grouped) item = "py-1";
    const list = (
        <ul className={`min-w-0 ${grid} ${grouped ? "gap-x-2 px-1.5" : "gap-2"}`}>
            {files.slice(0, more ? visible : files.length).map((file) => (
                <li key={file.id} className={`grid min-w-0 items-center ${item}`}>
                    {readable(file) ? (
                        <AttachmentFileActions
                            file={file}
                            compact={compact}
                            path={records?.find((entry) => entry.id === file.id)?.name}
                            onPreview={() => onOpen(file, available)}
                        />
                    ) : (
                        <Notice tone="neutral">
                            <bdi>{file.name}</bdi>{" "}
                            {file.bytes ? "exceeds the 25 MiB limit." : "is empty."}
                        </Notice>
                    )}
                </li>
            ))}
        </ul>
    );
    if (!grouped) return layout === "job" ? <div className="-mx-1.5">{list}</div> : list;

    return (
        <div className="min-w-0 overflow-hidden rounded-xl border border-primary-700 bg-white/3">
            <div className="flex items-center gap-2 border-b border-primary-700 px-3 py-2 text-xs font-medium text-primary-200">
                <Paperclip size={15} aria-hidden="true" />
                {files.length} attachments
            </div>
            {/* Two to four complete compact rows, each a 44px action with 4px above and below. */}
            <section
                data-ui="list-body"
                className="max-h-26 scroll-py-1 overflow-y-auto focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-400 [@media(min-height:42rem)]:max-h-39 [@media(min-height:60rem)]:max-h-52"
                aria-label="Attachments"
                tabIndex={0}
                onFocus={(event) => {
                    // Give native End and Tab the whole list on keyboard entry.
                    if (
                        more &&
                        (event.target === event.currentTarget ||
                            event.target.matches(":focus-visible"))
                    )
                        setVisible(files.length);
                }}
            >
                {list}
                <InfiniteScrollTrigger
                    itemCount={visible}
                    hasMore={more}
                    loading={false}
                    onLoadMore={() => setVisible((count) => count + batch)}
                    loadingLabel="Loading more attachments…"
                />
            </section>
        </div>
    );
}
