import { QueryStatus } from "@homelab/ui";
import { useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";
import { AttachmentList } from "./AttachmentList";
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
                <AttachmentList
                    layout={records ? "job" : "chat"}
                    files={available}
                    records={records}
                    onOpen={viewer.open}
                />
            )}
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
