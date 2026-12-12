import { checkBrowserViewerContextOutput } from "@homelab/contracts/generated/httpValidators";
import type { MiraBrowserTabs } from "@homelab/contracts/miraBrowser";
import { type RefObject, useEffect, useState } from "react";

import { useIdentityClient } from "../../identity/IdentityClientContext";
import type { BrowserClipboardControls } from "./BrowserClipboard";
import { BrowserPageActions, type PageNavigation } from "./BrowserPageActions";
import { type DesktopPageFrame, verifiedViewerRequest } from "./desktopBrowserPreview";

/** Show page actions at the operator's pointer in a streamed Windows tab.
 * @returns A dashboard menu bound to the displayed document.
 */
export function BrowserPageContextMenu({
    canvas,
    frame,
    url,
    tabs,
    navigate,
    clipboard,
    inspect,
}: {
    canvas: RefObject<HTMLCanvasElement | null>;
    frame: DesktopPageFrame;
    url: string;
    tabs: MiraBrowserTabs | null;
    navigate: PageNavigation;
    clipboard: BrowserClipboardControls | null;
    inspect: () => void;
}) {
    const identity = useIdentityClient();
    const [point, setPoint] = useState<{
        x: number;
        y: number;
        restoreFocus: () => void;
    } | null>(null);
    const [hit, setHit] = useState<{ link: string | null; image: string | null }>({
        link: null,
        image: null,
    });
    useEffect(() => {
        const element = canvas.current;
        if (!element) return;
        let lookup: AbortController | undefined;
        const show = (event: MouseEvent) => {
            event.preventDefault();
            lookup?.abort();
            const { signal } = (lookup = new AbortController());
            const rect = element.getBoundingClientRect();
            if (!rect.width || !rect.height) return;
            const keyboard = !event.clientX && !event.clientY;
            const x = keyboard ? rect.left + rect.width / 2 : event.clientX;
            const y = keyboard ? rect.top + rect.height / 2 : event.clientY;
            setHit({ link: null, image: null });
            setPoint({
                x,
                y,
                restoreFocus: () => element.focus({ preventScroll: true }),
            });
            void verifiedViewerRequest(
                identity,
                url,
                {
                    kind: "context",
                    tabId: frame.tabId,
                    documentId: frame.documentId,
                    x: Math.max(
                        0,
                        Math.min(
                            frame.width - 1,
                            Math.floor(((x - rect.left) * frame.width) / rect.width)
                        )
                    ),
                    y: Math.max(
                        0,
                        Math.min(
                            frame.height - 1,
                            Math.floor(((y - rect.top) * frame.height) / rect.height)
                        )
                    ),
                },
                signal
            )
                .then(async (response) => {
                    if (!response.ok) return;
                    const hit: unknown = await response.json();
                    if (!checkBrowserViewerContextOutput(hit))
                        throw new Error("Invalid browser context.");
                    if (!signal.aborted)
                        setHit({ link: hit.link, image: hit.image ?? null });
                    return;
                })
                .catch(() => {});
        };
        element.addEventListener("contextmenu", show);
        return () => {
            lookup?.abort();
            element.removeEventListener("contextmenu", show);
        };
    }, [canvas, frame, url, identity]);
    if (!point) return null;
    return (
        <BrowserPageActions
            point={point}
            link={hit.link}
            image={hit.image}
            tabId={frame.tabId}
            tabs={tabs}
            navigate={navigate}
            clipboard={clipboard}
            inspect={inspect}
        />
    );
}
