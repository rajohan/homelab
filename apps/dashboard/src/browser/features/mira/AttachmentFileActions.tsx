import { describeFile } from "@homelab/contracts/files";
import type { MiraAttachment } from "@homelab/contracts/mira";
import { BreakableName, buttonStyles, fileTypeIcons, formatMetric } from "@homelab/ui";
import { Download, Eye } from "lucide-react";
import { useId, useState } from "react";

import { AttachmentPreview } from "./AttachmentPreview";
import { attachmentUrl } from "./attachmentUrl";

/**
 * Preview or download the exact immutable file described by an approval snapshot.
 * @param props - Original file and optional public destination within the site.
 * @returns A shared review row with full names, type and size before any content is fetched.
 */
export function AttachmentFileActions({
    file,
    path,
}: {
    readonly file: Pick<MiraAttachment, "id" | "name" | "mediaType" | "bytes">;
    readonly path?: string;
}) {
    const [open, setOpen] = useState(false);
    const Icon = fileTypeIcons[describeFile(file).kind];
    const description = useId();
    return (
        <div className="@container/file flex min-w-0 items-center gap-1 py-1 first:pt-0 last:pb-0">
            <button
                type="button"
                className={buttonStyles({
                    variant: "ghost",
                    className:
                        "min-h-11 min-w-0 flex-1 justify-start gap-2 p-1.5 text-left font-normal whitespace-normal sm:min-h-11",
                })}
                aria-label={`Preview ${path ?? file.name}`}
                aria-describedby={description}
                title={`Preview ${path ?? file.name}`}
                onClick={() => setOpen(true)}
            >
                <Icon
                    size={18}
                    aria-hidden="true"
                    className="hidden shrink-0 text-accent-300 @min-[21rem]/file:block"
                />
                <span className="min-w-0 flex-1 space-y-0.5 wrap-anywhere">
                    <span className="block font-medium text-primary-100">
                        <BreakableName>{path ?? file.name}</BreakableName>
                    </span>
                    <span id={description} className="block text-xs text-primary-400">
                        {path && path !== file.name && (
                            <>
                                <BreakableName>{file.name}</BreakableName> ·{" "}
                            </>
                        )}
                        <span className="whitespace-nowrap">
                            {formatMetric(file.bytes, "bytes")}
                        </span>{" "}
                        · {file.mediaType}
                    </span>
                </span>
                <Eye size={19} aria-hidden="true" className="m-1 shrink-0" />
            </button>
            <a
                href={attachmentUrl(file.id)}
                download={file.name}
                aria-label={`Download ${file.name}`}
                title={`Download ${file.name}`}
                className={buttonStyles({
                    variant: "ghost",
                    className: "size-11 shrink-0 p-0",
                })}
            >
                <Download size={19} aria-hidden="true" />
            </a>
            {open && <AttachmentPreview file={file} onClose={() => setOpen(false)} />}
        </div>
    );
}
