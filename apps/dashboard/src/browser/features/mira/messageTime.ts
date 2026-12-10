import { format, isSameDay, isValid } from "date-fns";

import { conversationTime } from "./conversationTime";

/**
 * When a message was written, short enough to share a line with its reactions and actions
 * on a phone: the time of day, with the day and month before it when it is not from today,
 * and the year too when it is not from this year.
 * @param value - When the message was written, as an ISO timestamp.
 * @param today - The present, so a transcript reads every message against the same day.
 * @returns Such as `14:05`, `4 Dec · 14:05` or `4 Dec 2025 · 14:05`.
 */
export function messageTime(value: string, today: Date): string {
    const date = new Date(value);
    if (!isValid(date)) return "";
    const time = format(date, "HH:mm");
    return isSameDay(date, today) ? time : `${conversationTime(value, today)} · ${time}`;
}
