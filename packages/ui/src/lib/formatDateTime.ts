function pair(value: number) {
    return String(value).padStart(2, "0");
}

/**
 * Format a timestamp in the viewer's local timezone using the shared display convention.
 * @param value - An ISO timestamp, epoch milliseconds or Date.
 * @returns Separate day-first date and 24-hour time, or explicit unavailable placeholders.
 */
export function formatDateTimeParts(
    value: string | number | Date
): readonly [string, string] {
    const date = value instanceof Date ? value : new Date(value);
    if (!Number.isFinite(date.getTime())) return ["Unavailable", "—"];
    // Fixed numeric format on hot paths such as live logs and history axes.
    const year = date.getFullYear();
    const yearOfEra = String(year > 0 ? year : 1 - year).padStart(4, "0");
    return [
        `${pair(date.getDate())}.${pair(date.getMonth() + 1)}.${yearOfEra}`,
        `${pair(date.getHours())}:${pair(date.getMinutes())}:${pair(date.getSeconds())}`,
    ];
}

/**
 * Format a timestamp consistently across all browser interfaces.
 * @param value - An ISO timestamp, epoch milliseconds or Date.
 * @returns Local date and time separated by a middle dot.
 */
export function formatDateTime(value: string | number | Date): string {
    const [date, time] = formatDateTimeParts(value);
    return `${date} · ${time}`;
}
