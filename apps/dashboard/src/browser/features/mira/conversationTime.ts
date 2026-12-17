import { formatDateTimeParts, isSameDay } from "@homelab/ui";
const month = new Intl.DateTimeFormat("en-US", { month: "short" });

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
    if (!Number.isFinite(date.getTime())) return "";
    const time = formatDateTimeParts(date)[1].slice(0, 5);
    if (isSameDay(date, now)) return time;
    const year = date.getFullYear();
    const day =
        date.getDate() +
        " " +
        month.format(date) +
        (year === now.getFullYear() ? "" : " " + String(year).padStart(4, "0"));
    return context === "message" ? day + " · " + time : day;
}
