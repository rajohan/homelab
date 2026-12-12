import { httpOperations } from "@homelab/contracts/generated/http";
import { browserViewerConsole } from "@homelab/contracts/generated/httpValidators";
import { useEffect } from "react";

import type { BrowserConsoleBatch } from "./browserConsole";
import { viewerRequest } from "./desktopBrowserPreview";

/** Read the console of the tab on show from the browser on the PC while its panel is open.
 * @returns Nothing to draw: the lines go to the panel through `onLines`.
 */
export function DesktopBrowserConsoleFeed({
    accessId,
    epoch,
    onLines,
}: {
    readonly accessId: string;
    readonly epoch: string;
    readonly onLines: (batch: BrowserConsoleBatch) => void;
}) {
    useEffect(() => {
        const lifetime = new AbortController();
        const url = new URL(httpOperations.browserViewerConsole.path, location.href);
        url.searchParams.set("id", accessId);
        url.searchParams.set("epoch", epoch);
        let timer: ReturnType<typeof setTimeout> | undefined;
        let tab: string | null = null;
        let after = 0;
        const read = async () => {
            // A full batch means more lines wait: they are read at once.
            let more = false;
            try {
                const response = await viewerRequest(
                    url.href,
                    { kind: "console", after },
                    lifetime.signal
                );
                const reply: unknown = response.ok ? await response.json() : null;
                if (browserViewerConsole.checkOutput(reply)) {
                    const moved = reply.tabId !== tab;
                    if (moved && after > 0) {
                        // Another tab came on show: its console is read from its start,
                        // and the panel starts afresh with that reading.
                        tab = null;
                        after = 0;
                        more = true;
                    } else {
                        tab = reply.tabId;
                        after = reply.entries.at(-1)?.n ?? after;
                        more = reply.entries.length >= 100;
                        onLines({ reset: moved, entries: reply.entries });
                    }
                }
            } catch {
                // A missed reading is made up for by the next one.
            }
            if (!lifetime.signal.aborted)
                timer = setTimeout(() => void read(), more ? 0 : 1000);
        };
        void read();
        return () => {
            lifetime.abort();
            clearTimeout(timer);
        };
    }, [accessId, epoch, onLines]);
    return null;
}
