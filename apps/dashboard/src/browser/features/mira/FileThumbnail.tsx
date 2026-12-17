import type { MiraLibraryFile } from "@homelab/contracts/mira";
import { useState } from "react";

import { attachmentUrl } from "./attachmentUrl";
import { FileTypeBadge } from "./FileTypeBadge";
import { hasThumbnail } from "./libraryFile";

/**
 * Show an image, SVG drawing or PDF as its lazily loaded server thumbnail, and any other
 * file, or one the server could not draw, as its type badge. A photo fills a fixed frame;
 * any other thumbnail, which may be transparent or a GIF's first frame, shows whole.
 * @returns A decorative preview: the file's name is given in text beside it.
 */
export function FileThumbnail({
    file,
    frame,
}: {
    readonly file: Pick<MiraLibraryFile, "id" | "name" | "mediaType" | "category">;
    /** A fixed 4:3 tile, the picture's own proportions, or a small square. */
    readonly frame: "tile" | "natural" | "icon";
}) {
    const [failed, setFailed] = useState(false);
    const picture = hasThumbnail(file) && !failed;
    // Only a JPEG is sure to be an opaque photo that loses nothing at its edges.
    const fit = file.mediaType === "image/jpeg" ? "object-cover" : "object-contain";
    let box = "aspect-4/3 w-full";
    if (frame === "icon") box = "size-10 rounded-md";
    else if (frame === "natural" && picture) box = "min-h-12 w-full";
    return (
        <span
            className={`grid shrink-0 place-items-center overflow-hidden bg-surface-heading ${box}`}
        >
            {picture ? (
                <img
                    src={attachmentUrl(file.id, "thumbnail")}
                    alt=""
                    loading="lazy"
                    decoding="async"
                    onError={() => setFailed(true)}
                    className={frame === "natural" ? "h-auto w-full" : `size-full ${fit}`}
                />
            ) : (
                <FileTypeBadge file={file} size={frame === "icon" ? "icon" : "sheet"} />
            )}
        </span>
    );
}
