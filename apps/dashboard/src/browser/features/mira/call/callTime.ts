/** Format a call duration without wrapping at one hour.
 * @param seconds - Elapsed whole seconds.
 * @returns Minutes and seconds, prefixed with hours for longer calls.
 */
export function callTime(seconds: number): string {
    const minutes = Math.floor(seconds / 60);
    const parts = [minutes % 60, seconds % 60];
    if (minutes >= 60) parts.unshift(Math.floor(minutes / 60));
    return parts.map((part) => String(part).padStart(2, "0")).join(":");
}
