import { describeFile } from "@homelab/contracts/files";
import { BreakableName, buttonStyles, fileTypeIcons, formatMetric } from "@homelab/ui";
import { Download, Eye } from "lucide-react";
import { useId } from "react";

import { fileUrl, type ReadableFile } from "./attachmentUrl";
import { LibraryFileName } from "./LibraryFileName";

/**
 * Preview or download the selected message attachment or reviewed file.
 * @param props - Readable file, optional destination name and compact chat presentation.
 * @returns Preview and download controls with the full file name available before opening.
 */
export function AttachmentFileActions({
    file,
    path,
    compact = false,
    onPreview,
}: {
    readonly file: ReadableFile;
    readonly onPreview: () => void;
    readonly path?: string | undefined;
    readonly compact?: boolean;
}) {
    const Icon = fileTypeIcons[describeFile(file).kind];
    const description = useId();
    return (
        <div
            className={
                "@container/file flex min-w-0 items-center gap-1 " +
                (compact
                    ? "rounded-xl border border-white/10 bg-white/5 p-1"
                    : "py-1 first:pt-0 last:pb-0")
            }
        >
            <button
                type="button"
                className={buttonStyles({
                    variant: "ghost",
                    className: `min-h-11 min-w-0 flex-1 justify-start gap-2 px-1.5 text-left font-normal whitespace-normal sm:min-h-11 ${compact ? "py-0.5" : "py-1.5"}`,
                })}
                aria-label={`Preview ${path ?? file.name}`}
                aria-describedby={description}
                title={`Preview ${path ?? file.name}`}
                onClick={onPreview}
            >
                <Icon
                    size={18}
                    aria-hidden="true"
                    className={
                        compact
                            ? "shrink-0 text-accent-300"
                            : "hidden shrink-0 text-accent-300 @min-[21rem]/file:block"
                    }
                />
                <span className="min-w-0 flex-1 space-y-0.5 wrap-anywhere">
                    {compact ? (
                        <LibraryFileName name={file.name} />
                    ) : (
                        <span
                            className={
                                file.mail
                                    ? "line-clamp-2 font-medium text-primary-100"
                                    : "block font-medium text-primary-100"
                            }
                        >
                            <BreakableName>{path ?? file.name}</BreakableName>
                        </span>
                    )}
                    <span id={description} className="block text-xs text-primary-400">
                        {path && path !== file.name && (
                            <>
                                <BreakableName>{file.name}</BreakableName> ·{" "}
                            </>
                        )}
                        <span className="whitespace-nowrap">
                            {formatMetric(file.bytes, "bytes")}
                        </span>
                        {!compact && file.mediaType !== "application/octet-stream" && (
                            <> · {file.mediaType}</>
                        )}
                    </span>
                </span>
                {!compact && (
                    <Eye size={19} aria-hidden="true" className="m-1 shrink-0" />
                )}
            </button>
            <a
                href={fileUrl(file)}
                download={file.mail ? "" : file.name}
                aria-label={`Download ${file.name}`}
                title={`Download ${file.name}`}
                className={buttonStyles({
                    variant: "ghost",
                    className: "size-11 shrink-0 p-0",
                })}
            >
                <Download size={19} aria-hidden="true" />
            </a>
        </div>
    );
}
