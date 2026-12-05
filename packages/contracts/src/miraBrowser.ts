import { httpOperations } from "./generated/http";
import { checkBrowserDownloadName } from "./generated/httpValidators.js";
import type { ToolContracts } from "./generated/tools";

export const publicBrowserScope = "public-web";
export const internetBrowserScope = "internet-web";
export const connectedBrowserScope = "connected-web";

/** Identify a temporary session that can navigate between unrelated websites.
 * @param origins - Immutable site scope selected for the grant.
 * @returns Whether the session uses a broad website scope.
 */
export function unrestrictedBrowserSites(origins: readonly string[]) {
    return (
        origins.length === 1 &&
        (origins[0] === internetBrowserScope ||
            origins[0] === publicBrowserScope ||
            origins[0] === connectedBrowserScope)
    );
}

export const browserAddressRejected =
    "Choose a website within this browser session’s approved scope.";
export const miraBrowserKeys = httpOperations.browserViewerInput.keys;
export const miraBrowserModifiers = httpOperations.browserViewerInput.modifiers;
export type MiraBrowserConsole = ToolContracts["browser_console"]["output"];
export type MiraBrowserTabs = NonNullable<MiraBrowserConsole["tabs"]>;
export type MiraBrowserProfile = ToolContracts["browser_profiles"]["output"][number];
export type MiraBrowserAccessSummary = ToolContracts["browser_list"]["output"][number];
export type MiraBrowserUploadFile = ToolContracts["browser_uploads"]["output"][number];
export type MiraBrowserFileRequest = NonNullable<MiraBrowserConsole["fileRequest"]>;
export type MiraBrowserPreview = NonNullable<MiraBrowserConsole["preview"]>;
export type MiraBrowserWorkspaceCommand = Extract<
    ToolContracts["browser_command"]["input"]["operation"],
    { method: "tabs" }
>["input"];
/** Trim a suggested or edited filename and apply the server's permitted download name policy.
 * @param value - Name as displayed in the file dialog.
 * @returns The validated filename, or null when the user must change it.
 */
export function browserDownloadName(value: string | null): string | null {
    const name = value?.trim();
    return checkBrowserDownloadName(name) ? name : null;
}
