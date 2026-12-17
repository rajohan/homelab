/** Format elapsed wall time with at most two adjacent units.
 * @param ms - Difference in milliseconds, clamped for clock skew.
 * @returns A compact English duration for live activity and completed assignments.
 */
export function durationLabel(ms: number): string {
    const seconds = Math.max(0, Math.floor(ms / 1000));
    if (seconds < 60) return seconds + "s";
    const minutes = Math.floor(seconds / 60);
    if (minutes < 60) return minutes + "m " + (seconds % 60) + "s";
    const hours = Math.floor(minutes / 60);
    if (hours < 24) return hours + "h " + (minutes % 60) + "m";
    return Math.floor(hours / 24) + "d " + (hours % 24) + "h";
}
