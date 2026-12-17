import type { MiraLibraryFile } from "@homelab/contracts/mira";
import { formatDateTime, formatMetric, Timestamp } from "@homelab/ui";
import { Check } from "lucide-react";
import type { ReactNode } from "react";

import { FileThumbnail } from "./FileThumbnail";
import { fileCategories, fileFacts, fileOrigin } from "./libraryFile";
import { LibraryFileName } from "./LibraryFileName";

/**
 * Show one library file as a compact row with its type, size and date.
 * @returns A row that opens the file, or selects it in selection mode, with its menu.
 */
export function FileLibraryRow({
    triggerId,
    file,
    selecting,
    selected,
    onActivate,
    menu,
}: {
    readonly triggerId: string;
    readonly file: MiraLibraryFile;
    readonly selecting: boolean;
    readonly selected: boolean;
    /** Open the file, or toggle its selection in selection mode. */
    readonly onActivate: () => void;
    readonly menu: ReactNode;
}) {
    const type = fileCategories.find((category) => category.value === file.category);
    return (
        <li
            className={`group @container/file-row flex min-w-0 items-center gap-1 pr-1 transition-colors hover:bg-primary-800/60 motion-reduce:transition-none ${selected ? "bg-accent-900/30" : ""}`}
        >
            <button
                type="button"
                id={triggerId}
                aria-pressed={selecting ? selected : undefined}
                aria-current={!selecting && selected ? true : undefined}
                aria-label={`${selecting ? "Select" : "Open"} ${file.name}`}
                title={file.name}
                onClick={onActivate}
                className="grid min-w-0 flex-1 cursor-pointer grid-cols-[auto_minmax(0,1fr)] items-center gap-3 px-3 py-2 text-left outline-none focus-visible:ring-2 focus-visible:ring-accent-300 focus-visible:ring-inset @max-[15rem]/file-row:gap-1 @max-[15rem]/file-row:px-1.5 @min-[44rem]/file-row:grid-cols-[auto_minmax(0,1fr)_7rem_5.5rem_11rem]"
            >
                {/* In selection mode the box stands before the icon, which it leaves whole. */}
                <span className="flex items-center gap-2.5 @max-[15rem]/file-row:gap-1">
                    {selecting && (
                        <span
                            aria-hidden="true"
                            className={`grid size-5 shrink-0 place-items-center rounded border ${selected ? "border-accent-400 bg-accent-500 text-white" : "border-primary-400 bg-primary-950"}`}
                        >
                            {selected && <Check size={12} strokeWidth={3} />}
                        </span>
                    )}
                    <FileThumbnail file={file} frame="icon" />
                </span>
                <span className="min-w-0">
                    <LibraryFileName name={file.name} />
                    <span
                        title={fileOrigin(file)}
                        className="block truncate text-xs text-primary-400"
                    >
                        {fileOrigin(file)}
                    </span>
                    <span
                        title={formatDateTime(file.createdAt)}
                        className="block text-xs text-primary-400 tabular-nums @min-[44rem]/file-row:hidden"
                    >
                        {fileFacts(file)}
                    </span>
                </span>
                <span className="hidden truncate text-sm text-primary-300 @min-[44rem]/file-row:block">
                    {type?.kind}
                </span>
                <span className="hidden text-sm text-primary-300 tabular-nums @min-[44rem]/file-row:block">
                    {formatMetric(file.bytes, "bytes")}
                </span>
                <span className="hidden text-sm text-primary-400 tabular-nums @min-[44rem]/file-row:block">
                    <Timestamp value={file.createdAt} />
                </span>
            </button>
            {menu}
        </li>
    );
}
