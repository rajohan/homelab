import { describeFile } from "@homelab/contracts/files";
import { FileMarker, formatMetric, IconButton } from "@homelab/ui";
import { RotateCw, X } from "lucide-react";

import { durationLabel } from "./durationLabel";
import { fitsAttachmentLimit } from "./uploadChatAttachment";
import type { PendingUpload } from "./useAttachmentUploads";

/** Keep the original file in its slot until it is confirmed, retried or dismissed.
 * @param props - One transfer, its individual cancel action and current retry availability.
 * @returns Local progress and per-file recovery controls.
 */
export function PendingUploadRow({
    item,
    onRemove,
    onRetry,
}: {
    readonly item: PendingUpload;
    readonly onRemove: () => void;
    readonly onRetry: (() => void) | undefined;
}) {
    const { file, transfer, error } = item;
    const type = describeFile({ name: file.name, mediaType: file.type });
    const sent = transfer?.sent ?? 0;
    const percent = sent ? Math.floor((sent / file.size) * 100) : 0;
    const confirming = sent === file.size;
    let status = "Queued";
    if (transfer) status = confirming ? "Verifying…" : percent + "%";
    const remove = (error ? "Remove " : "Cancel upload of ") + file.name;
    return (
        <>
            <span className="ms-2 me-1">
                <FileMarker kind={type.kind} />
            </span>
            <div className="min-w-0 flex-1 py-1">
                <p
                    className="truncate text-sm font-medium text-primary-100"
                    title={file.name}
                >
                    {file.name}
                </p>
                {error ? (
                    <p
                        className="text-xs leading-5 wrap-anywhere text-red-300"
                        role="alert"
                    >
                        {error}
                    </p>
                ) : (
                    <>
                        <div className="flex flex-wrap justify-between gap-x-2 text-xs text-primary-400 tabular-nums">
                            <span>
                                {formatMetric(file.size, "bytes")}
                                {!!transfer?.seconds &&
                                    !confirming &&
                                    " · ~" +
                                        durationLabel(transfer.seconds * 1000) +
                                        " left"}
                            </span>
                            <span className="text-accent-300">{status}</span>
                        </div>
                        {transfer && (
                            <progress
                                className="mt-1 block h-1 w-full appearance-none overflow-hidden rounded-full bg-primary-700 accent-accent-400 [&::-moz-progress-bar]:bg-accent-400 [&::-webkit-progress-bar]:bg-primary-700 [&::-webkit-progress-value]:bg-accent-400"
                                aria-label={"Uploading " + file.name}
                                aria-valuetext={status}
                                value={sent}
                                max={file.size}
                            />
                        )}
                    </>
                )}
            </div>
            {error && fitsAttachmentLimit(file) && (
                <IconButton
                    icon={RotateCw}
                    label={"Retry upload of " + file.name}
                    disabled={!onRetry}
                    onClick={onRetry}
                />
            )}
            <IconButton
                data-remove-attachment
                icon={X}
                label={remove}
                onClick={onRemove}
            />
        </>
    );
}
