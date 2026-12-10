import type { MiraLibraryFile } from "@homelab/contracts/mira";

import { fileBadge } from "./libraryFile";

const tones: Readonly<Record<MiraLibraryFile["category"], string>> = {
    image: "bg-teal-500/15 text-teal-200 ring-teal-400/30",
    document: "bg-sky-500/15 text-sky-200 ring-sky-400/30",
    code: "bg-violet-500/15 text-violet-200 ring-violet-400/30",
    spreadsheet: "bg-emerald-500/15 text-emerald-200 ring-emerald-400/30",
    audioVideo: "bg-amber-500/15 text-amber-200 ring-amber-400/30",
    other: "bg-primary-700 text-primary-200 ring-primary-500/40",
};
const sizes = {
    sm: "size-10 rounded-md text-[0.6rem]",
    md: "size-14 rounded-lg text-xs",
    lg: "size-20 rounded-xl text-sm",
} as const;

/**
 * Show a file's type as a coloured tile with its short label, such as PDF or CSV.
 * @returns A decorative tile: the file's name and type are given in text beside it.
 */
export function FileTypeBadge({
    file,
    size = "md",
}: {
    readonly file: Pick<MiraLibraryFile, "name" | "mediaType" | "category">;
    readonly size?: keyof typeof sizes;
}) {
    return (
        <span
            aria-hidden="true"
            className={`inline-grid shrink-0 place-items-center font-bold tracking-wide ring-1 ring-inset ${sizes[size]} ${tones[file.category]}`}
        >
            {fileBadge(file)}
        </span>
    );
}
