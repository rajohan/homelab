/** Whether the browser uses the native iOS scrolling behavior for touch surfaces.
 * @returns True for touch WebKit with native overlaid scrollbars.
 */
export function usesNativeTouchScroll(): boolean {
    return globalThis.CSS?.supports("-webkit-touch-callout", "none") === true;
}
