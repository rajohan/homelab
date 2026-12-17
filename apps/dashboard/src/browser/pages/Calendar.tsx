import type { CalendarRange } from "@homelab/contracts/miraCalendar";
import {
    addDays,
    addMonths,
    Button,
    dayKey,
    EmptyState,
    ErrorNotice,
    gridStart,
    InfiniteScrollTrigger,
    Inspector,
    listContinuation,
    PageHeader,
    QueryStatus,
    startOfMonth,
    useClock,
} from "@homelab/ui";
import { skipToken, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import { CalendarDays, Plus } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { api } from "../api/client";
import { CalendarAgenda } from "../features/calendar/CalendarAgenda";
import { calendarDays, localDay } from "../features/calendar/calendarDays";
import { CalendarEditor } from "../features/calendar/CalendarEditor";
import { calendarLocation } from "../features/calendar/calendarLocation";
import { CalendarMonth } from "../features/calendar/CalendarMonth";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/** Show the calendar shared by the operator and Mira.
 * @returns A responsive month view and daily agenda backed by owned appointments.
 */
export function Calendar() {
    const {
        event: eventId,
        day: linkedDay,
        view,
    } = v.parse(calendarLocation, useSearch({ from: "/calendar" }));
    useLinkedDialogFocus(eventId, "event");
    const navigate = useNavigate({ from: "/calendar" });
    const linked = useQuery({
        queryKey: ["operations", "mira", "calendar-event", eventId],
        queryFn: eventId
            ? ({ signal }) => api.mira.calendar.get.query({ id: eventId }, { signal })
            : skipToken,
    });

    const [creating, setCreating] = useState(false);
    const event = eventId ? linked.data : null;
    const today = useClock("day");
    let day = linkedDay ? new Date(linkedDay + "T00:00:00") : today;
    if (!linkedDay && event)
        day = event.allDay
            ? localDay(Date.parse(event.startsAt))
            : new Date(event.startsAt);
    const month = startOfMonth(day);
    const start = gridStart(month);
    const end = gridStart(addDays(start, 42));
    const range = {
        start: start.toISOString(),
        end: end.toISOString(),
        timeZone: Intl.DateTimeFormat().resolvedOptions().timeZone,
    };
    const query = useInfiniteQuery({
        queryKey: ["operations", "mira", "calendar", range],
        initialPageParam: undefined as CalendarRange["after"],
        queryFn: ({ pageParam, signal }) =>
            api.mira.calendar.list.query(
                { ...range, ...(pageParam ? { after: pageParam } : {}) },
                { signal }
            ),
        getNextPageParam: (page) => page.next ?? undefined,
        refetchInterval: 120_000,
    });
    const appointments = calendarDays(
        query.data?.pages.flatMap((page) => page.items) ?? [],
        start,
        42
    );
    const select = (date: Date, period: "week" | "month" = view ?? "month") => {
        void navigate({
            search: { day: dayKey(date), ...(period === "week" && { view: period }) },
            resetScroll: false,
            replace: true,
        });
    };
    const move = (amount: number) =>
        select(view === "week" ? addDays(day, amount * 7) : addMonths(day, amount));
    const closeEvent = () => {
        setCreating(false);
        if (eventId) select(day);
    };
    return (
        <div className="@container/calendar flex min-w-0 flex-col space-y-4">
            <PageHeader
                title="Calendar"
                icon={CalendarDays}
                actions={
                    <Button
                        icon={Plus}
                        title="New event"
                        aria-label="New event"
                        className="@max-[17.5rem]/page-header:size-11 @max-[17.5rem]/page-header:p-0"
                        onClick={() => setCreating(true)}
                    >
                        <span className="@max-[17.5rem]/page-header:hidden">
                            New event
                        </span>
                    </Button>
                }
            />

            <div className="grid min-w-0 items-start gap-3 @min-[44rem]/calendar:grid-cols-[minmax(0,1.9fr)_minmax(14rem,1fr)]">
                <CalendarMonth
                    month={month}
                    selected={day}
                    appointments={appointments}
                    onSelect={select}
                    week={view === "week"}
                    ready={query.isSuccess && !query.hasNextPage}
                    onView={(period) => select(day, period)}
                    onMove={move}
                />
                <CalendarAgenda
                    key={dayKey(day)}
                    day={day}
                    events={appointments(day)}
                    onSelect={(item) =>
                        void navigate({
                            search: {
                                event: item.id,
                                day: dayKey(day),
                                ...(view && { view }),
                            },
                            resetScroll: false,
                        })
                    }
                    pending={query.isPending || (query.hasNextPage && !query.isError)}
                    failed={query.isError}
                />
            </div>
            <InfiniteScrollTrigger
                itemCount={query.data?.pages.length ?? 0}
                {...listContinuation(query, "Loading more events…")}
            />
            {eventId && !event && !creating && (
                <Inspector
                    editor
                    returnTo="calendar"
                    title="Calendar event"
                    icon={CalendarDays}
                    onClose={closeEvent}
                >
                    <QueryStatus query={linked} label="Opening event…" />
                    {linked.isSuccess && (
                        <EmptyState message="This event is no longer available." />
                    )}
                </Inspector>
            )}
            {event && linked.isError && <ErrorNotice error={linked.error} />}
            {(creating || event) && (
                <CalendarEditor
                    key={event?.id ?? "new"}
                    day={day}
                    event={event ?? undefined}
                    onClose={closeEvent}
                />
            )}
        </div>
    );
}
