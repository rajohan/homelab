import type { FilePresentation } from "@homelab/contracts/files";

import { fileTypeIcons } from "../../lib/fileTypeIcon";

const shades = {
    audio: "bg-sky-400/12 text-sky-300",
    video: "bg-violet-400/12 text-violet-300",
    image: "bg-violet-400/12 text-violet-300",
    pdf: "bg-red-400/12 text-red-300",
    code: "bg-accent-400/12 text-accent-300",
    json: "bg-amber-400/12 text-amber-300",
    table: "bg-green-400/12 text-green-300",
    markdown: "bg-sky-400/12 text-sky-300",
    text: "bg-white/6 text-primary-200",
};

/** Provide one file-type marker for the selected file and its transfer.
 * @param props - Display category, always accompanied by the visible file name.
 * @returns A decorative tile with the corresponding shared file icon.
 */
export function FileMarker({ kind }: { readonly kind: FilePresentation["kind"] }) {
    const Icon = fileTypeIcons[kind];
    return (
        <span
            className={
                "grid size-9 shrink-0 place-items-center rounded-lg " + shades[kind]
            }
            aria-hidden="true"
        >
            <Icon size={18} />
        </span>
    );
}
