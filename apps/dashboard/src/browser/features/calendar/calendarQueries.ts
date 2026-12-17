import type { CalendarRange } from "@homelab/contracts/miraCalendar";
import { skipToken, useInfiniteQuery, useQuery } from "@tanstack/react-query";

import { api } from "../../api/client";

/** Look up a single event for a notification or the calendar.
 * @param eventId - Owned event, if selected.
 * @returns The event and its request state.
 */
export function useCalendarEvent(eventId: string | undefined) {
    return useQuery({
        queryKey: ["operations", "mira", "calendar-event", eventId],
        queryFn: eventId
            ? ({ signal }) => api.mira.calendar.get.query({ id: eventId }, { signal })
            : skipToken,
    });
}

/** Share the calendar's time zone, pagination and refresh policy with linked agendas.
 * @param start - Inclusive local boundary.
 * @param end - Exclusive local boundary.
 * @param maintenanceOnly - Limit results to planned interruptions with linked incident observations.
 * @returns The pages of appointments for this interval.
 */
export function useCalendarRange(start: Date, end: Date, maintenanceOnly = false) {
    const range = {
        ...(maintenanceOnly && { maintenanceOnly }),
        start: start.toISOString(),
        end: end.toISOString(),
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    };
    return useInfiniteQuery({
        queryKey: ["operations", "mira", "calendar", range],
        initialPageParam: undefined as CalendarRange["after"],
        queryFn: ({ pageParam, signal }) =>
            api.mira.calendar.list.query(
                { ...range, ...(pageParam ? { after: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.next ?? undefined,
        refetchInterval: maintenanceOnly ? 30_000 : 120_000,
    });
}
