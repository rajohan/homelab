import { format, isSameDay, isSameYear, isValid } from "date-fns";

/**
 * Show today's time or a compact date, retaining the time on older messages.
 * @param value - ISO timestamp of the message or latest conversation activity.
 * @param now - Shared reference date for all visible rows.
 * @param context - Messages retain the time next to reactions, sidebar rows show only the older date.
 * @returns Local text such as `14:05`, `4 Dec` or `4 Dec 2025 · 14:05`.
 */
export function conversationTime(
    value: string,
    now: Date,
    context: "sidebar" | "message" = "sidebar"
): string {
    const date = new Date(value);
    if (!isValid(date)) return "";
    if (isSameDay(date, now)) return format(date, "HH:mm");
    const day = isSameYear(date, now) ? "d MMM" : "d MMM yyyy";
    return format(date, context === "message" ? day + " · HH:mm" : day);
}
