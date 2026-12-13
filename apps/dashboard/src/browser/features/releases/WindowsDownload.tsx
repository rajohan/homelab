import { buttonStyles } from "@homelab/ui";
import { Download } from "lucide-react";

/**
 * Recheck the release deadline when following a verified installer link.
 * @returns A Windows download action shared by Releases and Settings.
 */
export function WindowsDownload({
    url,
    expiresAt,
    refresh,
}: {
    readonly url: string;
    readonly expiresAt: number;
    readonly refresh: () => void;
}) {
    return (
        <a
            href={url}
            target="_blank"
            rel="noopener noreferrer"
            className={buttonStyles({ variant: "secondary", size: "sm" })}
            onClick={(event) => {
                if (!(expiresAt > Date.now())) {
                    event.preventDefault();
                    refresh();
                }
            }}
        >
            <Download size={16} aria-hidden="true" />
            Download app
        </a>
    );
}
