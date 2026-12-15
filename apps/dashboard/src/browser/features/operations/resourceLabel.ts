/** Capitalize a resource for display without changing its identifier or internal casing.
 * @param value - A host, application or service as reported by the source.
 * @returns A display label, or an empty string when the resource is absent.
 */
export function resourceLabel(value: string | null | undefined) {
    if (!value) return "";
    if (/^(db|dns|nas|pbs|pve|ups)$/i.test(value)) return value.toUpperCase();
    return value.charAt(0).toUpperCase() + value.slice(1);
}
