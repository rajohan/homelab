import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import { formatDateTimeParts, isSameDay } from "@homelab/ui";

/** Convert a calendar date to its floating all-day storage instant.
 * @param date - Day in the viewer's local calendar.
 * @returns UTC midnight milliseconds representing that same date.
 */
export function floatingDay(date: Date) {
    return new Date(0).setUTCFullYear(
        date.getFullYear(),
        date.getMonth(),
        date.getDate()
    );
}

/** Return a viewer-local date for a floating all-day instant.
 * @param instant - Absolute UTC midnight used to store a floating date.
 * @returns The matching local calendar day independent of browser offset.
 */
export function localDay(instant: number) {
    const date = new Date(instant);
    const local = new Date(0);
    local.setFullYear(date.getUTCFullYear(), date.getUTCMonth(), date.getUTCDate());
    local.setHours(0, 0, 0, 0);
    return local;
}

/** Index appointments once for the visible dates, including overnight events.
 * @param events - Calendar results with exclusive ends.
 * @param first - First date on the viewer's calendar.
 * @param count - Number of local calendar days to index.
 * @returns A day lookup ordered by all-day first, then time and title.
 */
export function calendarDays(
    events: readonly CalendarEvent[],
    first: Date,
    count: number
) {
    // Use date coordinates, not elapsed local milliseconds. DST does not
    // change the distance between two adjacent floating calendar dates.
    const step = 86_400_000;
    const from = floatingDay(first);
    const after = from + count * step;
    const days = new Map<number, CalendarEvent[]>();
    for (const event of events.toSorted(
        (a, b) =>
            Number(b.allDay) - Number(a.allDay) ||
            a.startsAt.localeCompare(b.startsAt) ||
            a.title.localeCompare(b.title)
    )) {
        const start = Date.parse(event.startsAt);
        const end = Date.parse(event.endsAt);
        const begins = event.allDay ? start : floatingDay(new Date(start));
        const until = event.allDay ? end : floatingDay(new Date(end - 1)) + step;
        for (
            let key = Math.max(from, begins);
            key < Math.min(after, until);
            key += step
        ) {
            const rows = days.get(key);
            if (rows) rows.push(event);
            else days.set(key, [event]);
        }
    }
    return (day: Date): readonly CalendarEvent[] => days.get(floatingDay(day)) ?? [];
}

const time = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const dateTime = new Intl.DateTimeFormat("en-GB", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
});

/** Format an appointment consistently in the calendar and linked date previews.
 * @param event - Owned appointment, including all-day and overnight intervals.
 * @returns The display interval in the viewer's time zone.
 */
export function calendarEventTime(event: CalendarEvent) {
    if (event.allDay) return "All day";
    const start = new Date(event.startsAt),
        end = new Date(event.endsAt);
    const duration = end.getTime() - start.getTime();
    if (event.maintenance && duration < 60_000 && isSameDay(start, end)) {
        const span = duration < 1000 ? "<1s" : Math.floor(duration / 1000) + "s";
        return formatDateTimeParts(start)[1] + " · " + span;
    }
    const clock = isSameDay(start, end) ? time : dateTime;
    return clock.format(start) + " – " + clock.format(end);
}
