import {
    DropdownMenu,
    type DropdownMenuAction,
    type DropdownMenuStepper,
} from "@homelab/ui";
import {
    CodeXml,
    Cookie,
    DatabaseZap,
    Download,
    ExternalLink,
    Maximize,
    Minimize,
    MonitorSmartphone,
    PenLine,
    RefreshCw,
    Scan,
    Square,
    SquareTerminal,
    Upload,
    ZoomIn,
} from "lucide-react";
import type { RefObject } from "react";

import type { BrowserViewControls } from "./useBrowserViewControls";

/** Place occasional browser actions behind the same menu used throughout the dashboard.
 * @returns A keyboard-accessible menu for the current display and control grant.
 */
export function BrowserMenu({
    view,
    busy,
    fullscreen,
    toggleFullscreen,
    files,
    manageDownloads,
    windows,
    openOnPc,
    annotate,
    page,
    devtools,
    console,
    responsive,
    stop,
    triggerRef,
}: {
    readonly view: BrowserViewControls | null;
    readonly busy: boolean;
    readonly fullscreen: boolean;
    readonly toggleFullscreen: (() => void) | null;
    /** Opens a file transfer, also beside Mira's work. Absent while the operator has no
     * use of the browser. */
    readonly files: ((kind: "upload" | "download") => void) | null;
    readonly manageDownloads: (() => void) | null;
    readonly windows: boolean;
    /** Opens all tabs in a window on the paired PC. Absent for a browser on the server. */
    readonly openOnPc: { readonly open: (() => void) | null } | null;
    /** Draws on the page as it is shown, for the chat. Absent where no chat takes it. */
    readonly annotate: {
        readonly active: boolean;
        readonly toggle: (() => void) | null;
    } | null;
    /** What the operator does to the page of the tab on show. */
    readonly page: ((action: "refresh" | "cookies" | "cache") => void) | null;
    readonly devtools: (() => void) | null;
    /** Opens or closes the panel with the page's console lines. */
    readonly console: { readonly open: boolean; readonly toggle: () => void };
    readonly responsive: (() => void) | null;
    readonly stop: () => void;
    /** The menu's button, which takes the focus back when a drawing closes. */
    readonly triggerRef: RefObject<HTMLButtonElement | null>;
}) {
    const actions: (DropdownMenuAction | DropdownMenuStepper)[] = [];
    if (openOnPc)
        actions.push({
            id: "open-on-pc",
            label: "Open on PC",
            icon: ExternalLink,
            disabled: !openOnPc.open,
            onSelect: () => openOnPc.open?.(),
        });
    if (annotate)
        actions.push({
            id: "annotate",
            label: annotate.active ? "Stop annotating" : "Annotate",
            icon: PenLine,
            disabled: !annotate.toggle,
            onSelect: () => annotate.toggle?.(),
        });
    actions.push(
        {
            id: "zoom",
            label: "Zoom",
            icon: ZoomIn,
            value: `${view?.zoom ?? 100}%`,
            decrease: { label: "Zoom out", onSelect: view?.zoomOut ?? null },
            increase: { label: "Zoom in", onSelect: view?.zoomIn ?? null },
        },
        {
            id: "fit",
            label: "Fit to pane",
            icon: Scan,
            disabled: !view?.fit,
            onSelect: () => view?.fit?.(),
        }
    );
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
            label: "Open DevTools",
            icon: CodeXml,
            disabled: !devtools,
            onSelect: () => devtools?.(),
        },
        {
            id: "console",
            label: console.open ? "Hide console" : "Console",
            icon: SquareTerminal,
            onSelect: console.toggle,
        },
        {
            id: "refresh",
            label: "Hard reload",
            icon: RefreshCw,
            disabled: !page,
            onSelect: () => page?.("refresh"),
        },
        {
            id: "cookies",
            label: "Clear cookies",
            icon: Cookie,
            disabled: !page,
            onSelect: () => page?.("cookies"),
        },
        {
            id: "cache",
            label: "Clear cache",
            icon: DatabaseZap,
            disabled: !page,
            onSelect: () => page?.("cache"),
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
            triggerRef={triggerRef}
            closeOnWindowBlur={windows}
        />
    );
}
