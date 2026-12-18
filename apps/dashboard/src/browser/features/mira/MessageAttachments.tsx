import { InfiniteScrollTrigger, QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";
import { useState } from "react";

import { api } from "../../api/client";
import { AttachmentFileActions } from "./AttachmentFileActions";
import { useAttachmentViewer } from "./useAttachmentViewer";

/**
 * Resolve readable files for a message or a job without granting access through its record.
 * @param props - Message IDs or the file names recorded separately by a code job.
 * @returns File actions for available attachments and a fallback for missing files.
 */
export function MessageAttachments(
    props:
        | {
              readonly ids: string[];
          }
        | {
              readonly records: readonly { id: string; name: string }[];
          }
) {
    const [visible, setVisible] = useState(8);
    const viewer = useAttachmentViewer("chat");
    const ids = "ids" in props ? props.ids : props.records.map((file) => file.id);
    const files = useQuery({
        queryKey: ["operations", "mira", "message-files", ids],
        queryFn: ({ signal }) => api.mira.files.metadata.query({ ids }, { signal }),
    });
    const records = "records" in props ? props.records : undefined;
    const available = files.data ?? [];
    const unresolved = records?.filter(
        (item) => !available.some((file) => file.id === item.id)
    );
    return (
        <div className="space-y-2">
            <QueryStatus query={files} label="Loading attachments…" />
            {available.length > 0 && (
                <div
                    className={
                        records
                            ? "-mx-1.5 divide-y divide-primary-700"
                            : "grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,15rem),1fr))] gap-2"
                    }
                >
                    {available.slice(0, visible).map((file) => (
                        <AttachmentFileActions
                            key={file.id}
                            file={file}
                            path={records?.find((item) => item.id === file.id)?.name}
                            compact={!records}
                            onPreview={() => viewer.open(file, available)}
                        />
                    ))}
                </div>
            )}
            <InfiniteScrollTrigger
                itemCount={visible}
                hasMore={available.length > visible}
                loading={false}
                onLoadMore={() => setVisible((count) => count + 8)}
                loadingLabel="Loading more attachments…"
            />
            {!!unresolved?.length && (
                <p className="text-sm wrap-anywhere text-primary-300">
                    {files.isSuccess ? "Unavailable" : "Recorded"} ·{" "}
                    {unresolved.map((item) => item.name).join(", ")}
                </p>
            )}
            {!records && files.isSuccess && available.length < ids.length && (
                <p className="text-xs text-primary-400">
                    Some attachments are no longer available.
                </p>
            )}
            {viewer.preview}
        </div>
    );
}
