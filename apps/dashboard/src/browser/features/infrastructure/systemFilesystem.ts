import type { FilesystemMetric } from "@homelab/contracts/infrastructure";

/** Find the system volume reported by a host's filesystem exporter.
 * @param host - The monitored host label.
 * @param filesystems - The current infrastructure filesystem observations.
 * @returns The root mount, or the HAOS data volume when Home Assistant reports it through /config.
 */
export function systemFilesystem(
    host: string | null,
    filesystems: readonly FilesystemMetric[]
) {
    return (
        filesystems.find((volume) => volume.host === host && volume.mount === "/") ??
        filesystems.find(
            (volume) =>
                volume.host === host &&
                volume.mount === "/config" &&
                volume.device === "Home Assistant System Monitor"
        )
    );
}
