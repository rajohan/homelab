import type { MiraChatFileEntry } from "@homelab/contracts/miraChatChanges";
import { CompactFilePath } from "@homelab/ui";
import { Download, FileWarning, type LucideIcon } from "lucide-react";

import { attachmentUrl } from "./attachmentUrl";
import { chatActivityAction, chatActivityRowHover } from "./chatActivityStyles";

const changeLabels = { added: "Added", modified: "Modified", deleted: "Deleted" };

/** Show a returned file or confirmed edit and the available preview and download actions.
 * @returns The compact content of a file history row.
 */
export function ChatFileRow({
    entry,
    icon: TitleIcon,
    onPreview,
}: {
    readonly entry: MiraChatFileEntry;
    readonly icon: LucideIcon;
    readonly onPreview: (entry: MiraChatFileEntry) => void;
}) {
    const { file, change } = entry;
    const name = change?.path ?? file?.name ?? "Unavailable file";
    const fileLabel = entry.kind === "check" ? "Job output" : "Attachment";
    const operation = change ? changeLabels[change.operation] : fileLabel;
    const body = (
        <>
            <TitleIcon
                size={15}
                aria-hidden="true"
                className="shrink-0 text-primary-400"
            />
            <CompactFilePath
                path={name}
                detail={operation}
                className="font-medium text-primary-100"
            />
            {change && !file && (
                <span title="Diff unavailable" className="shrink-0 text-primary-400">
                    <FileWarning size={14} aria-label="Diff unavailable" />
                </span>
            )}
            {change && change.additions !== null && change.deletions !== null && (
                <span className="ml-auto shrink-0 font-mono text-xs whitespace-nowrap tabular-nums">
                    <span className="text-emerald-300">+{change.additions}</span>{" "}
                    <span className="text-red-300">−{change.deletions}</span>
                </span>
            )}
        </>
    );
    return (
        <>
            {file ? (
                <button
                    type="button"
                    aria-label={`View ${name}`}
                    onClick={() => onPreview(entry)}
                    className={`${chatActivityAction} min-w-0 flex-1 cursor-pointer`}
                >
                    {body}
                </button>
            ) : (
                <div className={`${chatActivityAction} min-w-0 flex-1`}>{body}</div>
            )}
            {file && (
                <a
                    href={attachmentUrl(file.id)}
                    download={file.name}
                    aria-label={`Download ${file.name}`}
                    className={`${chatActivityRowHover} inline-flex size-11 shrink-0 items-center justify-center text-primary-300 hover:text-primary-100 sm:size-8 pointer-coarse:size-11`}
                >
                    <Download size={15} aria-hidden="true" />
                </a>
            )}
        </>
    );
}
