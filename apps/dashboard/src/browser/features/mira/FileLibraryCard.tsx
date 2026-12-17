import type { MiraLibraryFile } from "@homelab/contracts/mira";
import { formatDateTime } from "@homelab/ui";
import { Check } from "lucide-react";
import type { ReactNode } from "react";

import { FileThumbnail } from "./FileThumbnail";
import { fileFacts, fileOrigin } from "./libraryFile";
import { LibraryFileName } from "./LibraryFileName";

/**
 * Show one library file as a card: a picture or type badge, its name and where it is.
 * @returns A card that opens the file, or selects it in selection mode, with its menu.
 */
export function FileLibraryCard({
    triggerId,
    file,
    masonry,
    selecting,
    selected,
    onActivate,
    menu,
}: {
    readonly triggerId: string;
    readonly file: MiraLibraryFile;
    /** Keep the picture's own proportions in a column layout. */
    readonly masonry: boolean;
    readonly selecting: boolean;
    readonly selected: boolean;
    /** Open the file, or toggle its selection in selection mode. */
    readonly onActivate: () => void;
    readonly menu: ReactNode;
}) {
    return (
        <li
            className={`group relative min-w-0 overflow-hidden rounded-xl border bg-surface-card transition-colors focus-within:border-accent-400 hover:border-primary-500 motion-reduce:transition-none ${masonry ? "mb-3 break-inside-avoid" : ""} ${selected ? "border-accent-400 ring-1 ring-accent-400/60" : "border-primary-700"}`}
        >
            <button
                type="button"
                id={triggerId}
                aria-pressed={selecting ? selected : undefined}
                aria-current={!selecting && selected ? true : undefined}
                aria-label={`${selecting ? "Select" : "Open"} ${file.name}`}
                title={file.name}
                onClick={onActivate}
                className="block w-full cursor-pointer text-left outline-none focus-visible:ring-2 focus-visible:ring-accent-300 focus-visible:ring-inset"
            >
                <FileThumbnail file={file} frame={masonry ? "natural" : "tile"} />
                <span className="block space-y-0.5 border-t border-primary-700 px-3 py-2.5">
                    <LibraryFileName name={file.name} />

                    <span
                        title={fileOrigin(file)}
                        className="block truncate text-xs text-primary-400"
                    >
                        {fileOrigin(file)}
                    </span>
                    <span
                        title={formatDateTime(file.createdAt)}
                        className="block text-xs text-primary-400 tabular-nums"
                    >
                        {fileFacts(file)}
                    </span>
                </span>
            </button>
            {selecting && (
                <span
                    aria-hidden="true"
                    className={`pointer-events-none absolute top-2 left-2 grid size-6 place-items-center rounded-md border shadow-sm ${selected ? "border-accent-400 bg-accent-500 text-white" : "border-primary-400 bg-primary-950/80"}`}
                >
                    {selected && <Check size={15} strokeWidth={3} />}
                </span>
            )}
            <div className="absolute top-1.5 right-1.5 flex rounded-lg bg-primary-950/80 shadow-sm backdrop-blur-sm">
                {menu}
            </div>
        </li>
    );
}
