import { DropdownMenu, type DropdownMenuAction } from "@homelab/ui";
import {
    ClipboardPaste,
    CodeXml,
    Copy,
    Download,
    Maximize,
    Minimize,
    MonitorSmartphone,
    Scan,
    Square,
    SquareTerminal,
    Upload,
    ZoomIn,
    ZoomOut,
} from "lucide-react";

import type { BrowserViewControls } from "./useBrowserViewControls";

/** Place occasional browser actions behind the same menu used throughout the dashboard.
 * @returns A keyboard-accessible menu for the current display and control grant.
 */
export function BrowserMenu({
    view,
    control,
    busy,
    fullscreen,
    toggleFullscreen,
    files,
    manageDownloads,
    windows,
    devtools,
    console,
    responsive,
    stop,
}: {
    readonly view: BrowserViewControls | null;
    readonly control: boolean;
    readonly busy: boolean;
    readonly fullscreen: boolean;
    readonly toggleFullscreen: (() => void) | null;
    /** Opens a file transfer, also beside Mira's work. Absent while the operator has no
     * use of the browser. */
    readonly files: ((kind: "upload" | "download") => void) | null;
    readonly manageDownloads: (() => void) | null;
    readonly windows: boolean;
    readonly devtools: (() => void) | null;
    /** Opens or closes the panel with the page's console lines. */
    readonly console: { readonly open: boolean; readonly toggle: () => void };
    readonly responsive: (() => void) | null;
    readonly stop: () => void;
}) {
    const actions: DropdownMenuAction[] = [
        {
            id: "zoom-in",
            label: "Zoom in",
            icon: ZoomIn,
            disabled: !view?.zoomIn,
            onSelect: () => view?.zoomIn?.(),
        },
        {
            id: "zoom-out",
            label: "Zoom out",
            icon: ZoomOut,
            disabled: !view?.zoomOut,
            onSelect: () => view?.zoomOut?.(),
        },
        {
            id: "fit",
            label: "Fit to pane",
            icon: Scan,
            disabled: !view?.fit,
            onSelect: () => view?.fit?.(),
        },
    ];
    if (toggleFullscreen)
        actions.push({
            id: "fullscreen",
            label: fullscreen ? "Exit full screen" : "Full screen",
            icon: fullscreen ? Minimize : Maximize,
            onSelect: toggleFullscreen,
        });
    actions.push(
        {
            id: "responsive",
            label: "Responsive view",
            icon: MonitorSmartphone,
            disabled: !responsive,
            onSelect: () => responsive?.(),
        },
        {
            id: "devtools",
            label: windows ? "Developer tools on paired PC" : "Developer tools",
            icon: CodeXml,
            disabled: !devtools,
            onSelect: () => devtools?.(),
        },
        {
            id: "console",
            label: console.open ? "Hide console" : "Console",
            icon: SquareTerminal,
            onSelect: console.toggle,
        }
    );
    if (control)
        actions.push(
            {
                id: "copy",
                label: "Copy",
                icon: Copy,
                disabled: !view?.copy,
                onSelect: () => view?.copy?.(),
            },
            {
                id: "paste",
                label: "Paste",
                icon: ClipboardPaste,
                disabled: !view?.paste,
                onSelect: () => view?.paste?.(),
            }
        );
    if (files)
        actions.push(
            {
                id: "upload",
                label: "Upload file",
                icon: Upload,
                onSelect: () => files("upload"),
            },
            {
                id: "download",
                label: "Save file to chat",
                icon: Download,
                onSelect: () => files("download"),
            }
        );
    actions.push(
        {
            id: "mira-downloads",
            label: "Mira’s download access",
            icon: Download,
            disabled: !manageDownloads || busy,
            onSelect: () => manageDownloads?.(),
        },
        {
            id: "stop",
            label: "Stop browser",
            icon: Square,
            danger: true,
            disabled: busy,
            onSelect: stop,
        }
    );
    return (
        <DropdownMenu
            label="Browser menu"
            actions={actions}
            closeOnWindowBlur={windows}
        />
    );
}
