import { checkBrowserViewerContextOutput } from "@homelab/contracts/generated/httpValidators";
import type {
    MiraBrowserTabs,
    MiraBrowserWorkspaceCommand,
} from "@homelab/contracts/miraBrowser";
import { DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import {
    ArrowLeft,
    ArrowRight,
    ClipboardPaste,
    Code,
    Copy,
    Link,
    RotateCw,
    SquareArrowOutUpRight,
} from "lucide-react";
import { type RefObject, useEffect, useState } from "react";

import type { BrowserClipboardControls } from "./BrowserClipboard";
import { type DesktopPageFrame, viewerRequest } from "./desktopBrowserPreview";

export type PageNavigation = (command: MiraBrowserWorkspaceCommand) => void;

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
    const [point, setPoint] = useState<{
        x: number;
        y: number;
        restoreFocus: () => void;
    } | null>(null);
    const [link, setLink] = useState<string | null>(null);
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
            setLink(null);
            setPoint({
                x,
                y,
                restoreFocus: () => element.focus({ preventScroll: true }),
            });
            void viewerRequest(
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
                    if (!signal.aborted) setLink(hit.link);
                    return;
                })
                .catch(() => {});
        };
        element.addEventListener("contextmenu", show);
        return () => {
            lookup?.abort();
            element.removeEventListener("contextmenu", show);
        };
    }, [canvas, frame, url]);
    if (!point) return null;
    const tabId = frame.tabId;
    const current = tabs?.selectedId === tabId;
    const actions: DropdownMenuAction[] = [
        ...(link
            ? [
                  {
                      id: "open-link",
                      label: "Open link in new tab",
                      icon: SquareArrowOutUpRight,
                      disabled: !current || (tabs?.items.length ?? 8) >= 8,
                      onSelect: () => navigate({ action: "open", url: link }),
                  },
                  {
                      id: "copy-link",
                      label: "Copy link address",
                      icon: Link,
                      disabled: !clipboard,
                      onSelect: () => clipboard?.copyLink(link),
                  },
              ]
            : []),
        {
            id: "back",
            label: "Back",
            icon: ArrowLeft,
            disabled: !current || !tabs?.canGoBack,
            onSelect: () => navigate({ action: "back", tabId }),
        },
        {
            id: "forward",
            label: "Forward",
            icon: ArrowRight,
            disabled: !current || !tabs?.canGoForward,
            onSelect: () => navigate({ action: "forward", tabId }),
        },
        {
            id: "reload",
            label: "Reload",
            icon: RotateCw,
            disabled: !current,
            onSelect: () => navigate({ action: "reload", tabId }),
        },
        {
            id: "copy",
            label: "Copy selection",
            icon: Copy,
            disabled: !clipboard,
            onSelect: () => clipboard?.copySelection(),
        },
        {
            id: "paste",
            label: "Paste",
            icon: ClipboardPaste,
            disabled: !clipboard,
            onSelect: () => clipboard?.paste(),
        },
        { id: "inspect", label: "Developer tools", icon: Code, onSelect: inspect },
    ];
    return <DropdownMenu point={point} label="Page actions" actions={actions} />;
}
