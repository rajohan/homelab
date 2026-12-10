import { format, isSameDay, isSameYear, isValid } from "date-fns";

/**
 * When a conversation was last active, as the sidebar shows it in the viewer's time zone:
 * the time today, otherwise the day and month, and the year only when it is not this year.
 * @param value - The conversation's last activity as an ISO timestamp.
 * @param now - The present, so a list shows every row against the same moment.
 * @returns Such as `14:05`, `4 Dec` or `4 Dec 2025`.
 */
export function conversationTime(value: string, now: Date): string {
    const date = new Date(value);
    if (!isValid(date)) return "";
    if (isSameDay(date, now)) return format(date, "HH:mm");
    return format(date, isSameYear(date, now) ? "d MMM" : "d MMM yyyy");
}
