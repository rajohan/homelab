/** Check a Markdown image source against the common display and insertion policy.
 * @param src - Address entered by the author.
 * @returns Whether the image can be displayed.
 */
export function markdownImageUrl(src: string) {
    const base = globalThis.location?.href ?? "https://dashboard.invalid/";
    const url = URL.canParse(src, base) ? new URL(src, base) : undefined;
    const local = url?.origin === new URL(base).origin;
    return Boolean(
        src &&
        !/^http:/i.test(src.trim()) &&
        url &&
        !url.username &&
        !url.password &&
        ((local &&
            ["http:", "https:"].includes(url.protocol) &&
            (/\.(?:avif|gif|jpe?g|png|svg|webp)$/i.test(url.pathname) ||
                /^\/api\/mira\/files\/[a-f\d-]+$/i.test(url.pathname))) ||
            (!local && url.protocol === "https:"))
    );
}
