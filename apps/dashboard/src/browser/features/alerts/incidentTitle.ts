/** Space monitoring's compact rule names without rewriting prose from other publishers.
 * @param name - The exact rule identifier, also kept in the incident details.
 * @returns A title for incident feeds, notifications and Overview.
 */
export function incidentTitle(name: string) {
    if (!/^[A-Z][a-zA-Z0-9]+$/.test(name)) return name;
    return name
        .replaceAll(/([A-Z])([A-Z][a-z])/g, "$1 $2")
        .replaceAll(/([a-z\d])([A-Z])/g, "$1 $2")
        .replaceAll(/\bNV Me\b/g, "NVMe")
        .replaceAll(/\bDo H\b/g, "DoH")
        .replaceAll(/\bDns\b/g, "DNS");
}
