import { useQuery } from "@tanstack/react-query";
import { addDays, parseISO } from "date-fns";

import { api } from "../../api/client";
import { calendarEventTime, eventsOnDay } from "./calendarDays";

const dayFormat = new Intl.DateTimeFormat("en-GB", { dateStyle: "full" });

/** Show appointments intersecting a linked local day, including floating all-day events.
 * @returns Up to three appointments and an indication when the agenda contains more.
 */
export function DayReferencePreview({ date }: { date: string }) {
    const day = parseISO(date);
    const range = {
        start: day.toISOString(),
        end: addDays(day, 1).toISOString(),
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    };
    const query = useQuery({
        queryKey: ["operations", "mira", "calendar-day", range],
        queryFn: ({ signal }) => api.mira.calendar.list.query(range, { signal }),
        staleTime: 15_000,
    });
    const events = eventsOnDay(query.data?.items ?? [], day);
    return (
        <>
            <p className="font-medium">{dayFormat.format(day)}</p>
            {events.slice(0, 3).map((event) => (
                <p key={event.id} className="flex items-baseline gap-2">
                    <span className="shrink-0 text-xs text-primary-300 tabular-nums">
                        {calendarEventTime(event)}
                    </span>
                    <span className="min-w-0 wrap-anywhere">{event.title}</span>
                </p>
            ))}
            {(events.length > 3 || query.data?.next) && (
                <p className="text-xs text-primary-300">More in calendar</p>
            )}
            {events.length === 0 && (
                <p className="text-primary-300">
                    {query.isPending && "Loading appointments…"}
                    {query.isError && "Could not load appointments."}
                    {query.isSuccess && "No appointments."}
                </p>
            )}
        </>
    );
}
