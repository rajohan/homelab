/** Name the other site an image would be fetched from.
 * @param src - Address entered by the author.
 * @returns The external host, or undefined for an image served by this application.
 */
export function markdownImageHost(src: string) {
    const base = globalThis.location?.href ?? "https://dashboard.invalid/";
    if (!URL.canParse(src, base)) return;
    const url = new URL(src, base);
    return url.origin === new URL(base).origin ? undefined : url.host;
}
