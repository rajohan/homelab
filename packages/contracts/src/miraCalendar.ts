import { TZDate } from "@date-fns/tz";

import type { ToolContracts } from "./generated/tools";

export type CalendarInput = ToolContracts["calendar_create"]["input"];
export type CalendarRange = ToolContracts["calendar_list"]["input"];
export type CalendarEvent = NonNullable<ToolContracts["calendar_get"]["output"]>;

/** Resolve the end of a timed event or a floating date in its source zone.
 * @param value - Stored interval with its optional IANA time zone.
 * @returns Epoch milliseconds at the exclusive end, using UTC−12 for legacy floating dates.
 */
export function calendarEndTimestamp(value: {
    allDay: boolean;
    endsAt: string;
    timeZone?: string | null | undefined;
}) {
    const end = new Date(value.endsAt);
    if (!value.allDay) return end.getTime();
    if (!value.timeZone) return end.getTime() + 12 * 3_600_000;
    const year = end.getUTCFullYear();
    const month = end.getUTCMonth();
    const day = end.getUTCDate();
    const local = new TZDate(year, month, day, value.timeZone);
    // Date's numeric constructor maps years 0–99 to 1900–1999.
    if (year >= 0 && year < 100) local.setFullYear(year, month, day);
    return local.getTime();
}
/** Resolve a reminder one calendar day before an event in its original IANA zone.
 * @param start - Appointment start in epoch milliseconds.
 * @param timeZone - Appointment's stored time zone.
 * @returns Epoch milliseconds, retaining the local clock time across a DST transition.
 */
export function previousCalendarDayTimestamp(start: number, timeZone: string) {
    const date = new TZDate(start, timeZone);
    return date.setDate(date.getDate() - 1);
}
