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
    Eraser,
    Image,
    Link,
    Link2,
    RefreshCw,
    RotateCw,
    SquareArrowOutUpRight,
    TextSelect,
} from "lucide-react";

import type { BrowserClipboardControls } from "./BrowserClipboard";

export type PageNavigation = (command: MiraBrowserWorkspaceCommand) => void;

/** List what the operator can do with the page under a secondary click.
 * @returns A dashboard menu at the pointer, for a streamed tab of either browser.
 */
export function BrowserPageActions({
    point,
    link,
    image,
    tabId,
    tabs,
    navigate,
    clipboard,
    inspect,
}: {
    readonly point: { x: number; y: number; restoreFocus: () => void };
    readonly link: string | null;
    readonly image: string | null;
    readonly tabId: string | null;
    readonly tabs: MiraBrowserTabs | null;
    readonly navigate: PageNavigation;
    readonly clipboard: BrowserClipboardControls | null;
    /** Opens the page's developer tools, where the browser has them. */
    readonly inspect: (() => void) | null;
}) {
    const current = tabId !== null && tabs?.selectedId === tabId;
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
        ...(image
            ? [
                  {
                      id: "copy-image",
                      label: "Copy image",
                      icon: Image,
                      disabled: !clipboard,
                      onSelect: () => clipboard?.copyImage(image),
                  },
                  {
                      id: "copy-image-address",
                      label: "Copy image address",
                      icon: Link2,
                      disabled: !clipboard,
                      onSelect: () => clipboard?.copyLink(image),
                  },
              ]
            : []),
        {
            id: "back",
            label: "Back",
            icon: ArrowLeft,
            disabled: !tabId || !current || !tabs?.canGoBack,
            onSelect: () => tabId && navigate({ action: "back", tabId }),
        },
        {
            id: "forward",
            label: "Forward",
            icon: ArrowRight,
            disabled: !tabId || !current || !tabs?.canGoForward,
            onSelect: () => tabId && navigate({ action: "forward", tabId }),
        },
        {
            id: "reload",
            label: "Reload",
            icon: RotateCw,
            disabled: !tabId || !current,
            onSelect: () => tabId && navigate({ action: "reload", tabId }),
        },
        {
            id: "refresh",
            label: "Hard reload",
            icon: RefreshCw,
            disabled: !tabId || !current,
            onSelect: () => tabId && navigate({ action: "refresh", tabId }),
        },
        {
            id: "clear",
            label: "Clear data for this site",
            icon: Eraser,
            disabled: !tabId || !current,
            onSelect: () => tabId && navigate({ action: "clear", tabId }),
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
        {
            id: "select-all",
            label: "Select all",
            icon: TextSelect,
            disabled: !clipboard,
            onSelect: () => clipboard?.selectAll(),
        },
        ...(inspect
            ? [{ id: "inspect", label: "Developer tools", icon: Code, onSelect: inspect }]
            : []),
    ];
    return <DropdownMenu point={point} label="Page actions" actions={actions} />;
}
