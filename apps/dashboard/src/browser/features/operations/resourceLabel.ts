/** Capitalize a resource for display without changing its identifier or internal casing.
 * @param value - A host, application or service as reported by the source.
 * @returns A display label, or an empty string when the resource is absent.
 */
export function resourceLabel(value: string | null | undefined) {
    if (!value) return "";
    if (/^(db|dns|nas|pbs|pve|ups)$/i.test(value)) return value.toUpperCase();
    return value.charAt(0).toUpperCase() + value.slice(1);
}

/** Give pool types their familiar short names without changing exporter labels.
 * @param type - The plug-in name returned by Proxmox.
 * @returns The same display name in inventory, history and forecasts.
 */
export function storageTypeLabel(type: string) {
    if (/^(nfs|pbs|zfs|lvm|cifs|rbd|iscsi)$/i.test(type)) return type.toUpperCase();
    if (type === "zfspool") return "ZFS";
    if (type === "dir") return "Directory";
    if (type === "lvmthin") return "LVM thin";
    return resourceLabel(type);
}
