import { httpOperations } from "./generated/http";
import { checkBrowserDownloadName } from "./generated/httpValidators.js";
import type { ToolContracts } from "./generated/tools";

export const publicBrowserScope = "public-web";
export const internetBrowserScope = "internet-web";
export const connectedBrowserScope = "connected-web";

/** Name a browser profile by the site scope used for access and deletion.
 * @param origins - Immutable site scope selected for the grant.
 * @returns A broad website scope or each allowed origin.
 */
export function browserProfileSites(origins: readonly string[]) {
    if (
        origins.length === 1 &&
        (origins[0] === internetBrowserScope ||
            origins[0] === publicBrowserScope ||
            origins[0] === connectedBrowserScope)
    )
        return "All websites";
    return origins.join(", ");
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
