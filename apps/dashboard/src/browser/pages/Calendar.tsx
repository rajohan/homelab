import type { CalendarRange } from "@homelab/contracts/miraCalendar";
import {
    Button,
    ErrorNotice,
    InfiniteScrollTrigger,
    LoadingState,
    Modal,
    PageHeader,
} from "@homelab/ui";
import { skipToken, useInfiniteQuery, useQuery } from "@tanstack/react-query";
import { useNavigate, useSearch } from "@tanstack/react-router";
import {
    addDays,
    endOfMonth,
    format,
    parseISO,
    startOfMonth,
    startOfWeek,
} from "date-fns";
import { CalendarDays, Plus } from "lucide-react";
import { useState } from "react";
import * as v from "valibot";

import { api } from "../api/client";
import { CalendarAgenda } from "../features/calendar/CalendarAgenda";
import { eventsOnDay, localDay } from "../features/calendar/calendarDays";
import { CalendarEditor } from "../features/calendar/CalendarEditor";
import { calendarLocation } from "../features/calendar/calendarLocation";
import { CalendarMonth } from "../features/calendar/CalendarMonth";
import { useLinkedDialogFocus } from "../layout/useLinkedDialogFocus";

/** Show the calendar shared by the operator and Mira.
 * @returns A responsive month view and daily agenda backed by owned appointments.
 */
export function Calendar() {
    const { event: eventId, day: linkedDay } = v.parse(
        calendarLocation,
        useSearch({ from: "/calendar" })
    );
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
    const [today] = useState(() => new Date());
    let day = linkedDay ? parseISO(linkedDay) : today;
    if (!linkedDay && event)
        day = event.allDay
            ? localDay(Date.parse(event.startsAt))
            : new Date(event.startsAt);
    const month = startOfMonth(day);
    const start = startOfWeek(startOfMonth(month), { weekStartsOn: 1 });
    const end = addDays(start, 42);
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
    const events = query.data?.pages.flatMap((page) => page.items) ?? [];
    const select = (date: Date) => {
        void navigate({
            search: { day: format(date, "yyyy-MM-dd") },
            resetScroll: false,
            replace: true,
        });
    };
    const move = (date: Date) => {
        const first = startOfMonth(date);
        select(
            new Date(
                first.getFullYear(),
                first.getMonth(),
                Math.min(day.getDate(), endOfMonth(first).getDate())
            )
        );
    };
    const closeEvent = () => {
        setCreating(false);
        if (eventId) select(day);
    };
    return (
        <div className="@container/calendar flex min-w-0 flex-col gap-3">
            <PageHeader
                title="Calendar"
                icon={CalendarDays}
                actions={
                    <Button icon={Plus} onClick={() => setCreating(true)}>
                        New event
                    </Button>
                }
            />
            {query.isPending && <LoadingState label="Loading calendar…" />}
            <div className="grid min-w-0 items-start gap-3 @min-[44rem]/calendar:grid-cols-[minmax(0,1.9fr)_minmax(14rem,1fr)]">
                <CalendarMonth
                    month={month}
                    selected={day}
                    events={events}
                    onSelect={select}
                    onMonth={move}
                />
                <CalendarAgenda
                    day={day}
                    events={eventsOnDay(events, day)}
                    onSelect={(item) =>
                        void navigate({
                            search: {
                                event: item.id,
                                day: format(day, "yyyy-MM-dd"),
                            },
                            resetScroll: false,
                        })
                    }
                    ready={query.isSuccess && !query.hasNextPage}
                />
            </div>
            <InfiniteScrollTrigger
                itemCount={events.length}
                hasMore={query.hasNextPage}
                loading={query.isFetchingNextPage}
                refreshing={query.isFetching && !query.isFetchingNextPage}
                error={query.error ?? undefined}
                onLoadMore={() =>
                    void (query.isError && !query.isFetchNextPageError
                        ? query.refetch()
                        : query.fetchNextPage())
                }
                loadingLabel="Loading more events…"
            />
            {eventId && !event && !creating && (
                <Modal title="Calendar event" icon={CalendarDays} onClose={closeEvent}>
                    {linked.isPending && <LoadingState label="Opening event…" />}
                    {linked.isError && <ErrorNotice error={linked.error} />}
                    {linked.isSuccess && (
                        <p className="text-sm text-primary-300">
                            This event is no longer available.
                        </p>
                    )}
                </Modal>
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
