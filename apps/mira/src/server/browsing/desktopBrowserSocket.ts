import { readdir } from "node:fs/promises";
import path from "node:path";

import * as v from "valibot";

import { browserLiveSocket } from "./liveSocket";

/** Locate the paired-device relay beside the host's existing private display socket.
 * @param directory - Shared, trusted Mira storage.
 * @param hostId - The host identity obtained from the browser process reservation.
 * @returns Absolute Unix socket path, never supplied by a device or page.
 */
export function desktopBrowserSocket(directory: string, hostId: string) {
    return browserLiveSocket(directory, hostId).replace(/\.sock$/u, ".pc");
}

/** Find the installed private browser host before a device owns a specific session.
 * @param directory - Existing dashboard/Mira shared storage.
 * @returns Socket path only when the deployment has an unambiguous host.
 */
export async function findDesktopBrowserSocket(directory: string) {
    const entries = await readdir(path.join(directory, ".browser-live"), {
        withFileTypes: true,
    });
    const hosts = entries.filter(
        (entry) =>
            entry.isSocket() &&
            entry.name.endsWith(".pc") &&
            v.is(v.pipe(v.string(), v.uuid()), entry.name.slice(0, -3))
    );
    return hosts.length === 1
        ? desktopBrowserSocket(directory, hosts[0]!.name.slice(0, -3))
        : null;
}
