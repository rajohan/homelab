import type { HttpContracts } from "./generated/http";

type ViewerName = Extract<keyof HttpContracts, `browserViewer${string}`>;
export type DesktopBrowserViewerRequest = HttpContracts[ViewerName]["input"];
export type DesktopBrowserPageInput =
    HttpContracts["browserViewerInput"]["input"]["input"];
export type DesktopBrowserWindowAction = Extract<
    DesktopBrowserViewerRequest,
    { kind: "foreground" | "devtools" }
>["kind"];
