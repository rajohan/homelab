import {
    Archive,
    BellRing,
    Boxes,
    ClipboardCheck,
    Database,
    Download,
    FileCode2,
    HardDrive,
    Layers,
    ListChecks,
    Network,
    RefreshCw,
    Server,
    ShieldCheck,
} from "lucide-react";

const families = new Map([
    ["updates", Download],
    ["homelab", FileCode2],
    ["backups", Archive],
    ["backup", Archive],
    ["maintenance", RefreshCw],
    ["monitoring", BellRing],
    ["alerts", BellRing],
    ["releases", Layers],
    ["infrastructure", Server],
    ["applications", Boxes],
    ["storage", HardDrive],
    ["system", Database],
    ["network", Network],
    ["security", ShieldCheck],
    ["inventory", ClipboardCheck],
]);

/** Use the same action family for scheduled work, running work and its execution history.
 * @param action - Stable worker action, optionally suffixed with a target.
 * @returns A family icon, or the jobs icon for unrecognized actions.
 */
export function jobIcon(action: string) {
    return families.get(action.split(".", 1)[0] ?? "") ?? ListChecks;
}
