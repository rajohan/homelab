import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import {
    EmptyState,
    InfiniteScrollTrigger,
    isSameDay,
    listContinuation,
    LoadingState,
    OpenArrow,
    SectionPanel,
    useClock,
} from "@homelab/ui";
import { Bell, CalendarClock, MapPin, Wrench } from "lucide-react";

import { calendarEventTime } from "./calendarDays";
import type { useCalendarRange } from "./calendarQueries";
import { maintenanceSummary } from "./maintenanceScope";

const dayFormat = new Intl.DateTimeFormat("en-GB", {
    weekday: "long",
    day: "numeric",
    month: "long",
});
const time = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });
const dateTime = new Intl.DateTimeFormat("en-GB", {
    day: "numeric",
    month: "short",
    hour: "2-digit",
    minute: "2-digit",
});

function formatReminder(who: string, instant: string | null, day: Date) {
    if (!instant) return null;
    const date = new Date(instant);
    const clock = isSameDay(date, day) ? time : dateTime;
    return `${who} · ${clock.format(date)}`;
}

/** Present appointments for one day, with the complete time span of overnight events.
 * @param props - Display date, overlapping appointments, query state and edit handler.
 * @returns Daily agenda with an accessible action for each event.
 */
export function CalendarAgenda({
    day,
    events,
    onSelect,
    query,
}: {
    day: Date;
    events: readonly CalendarEvent[];
    onSelect: (event: CalendarEvent) => void;
    query: ReturnType<typeof useCalendarRange>;
}) {
    const now = useClock("minute");
    const next = isSameDay(day, now)
        ? events.find(
              (event) => !event.allDay && Date.parse(event.startsAt) > now.getTime()
          )
        : undefined;
    return (
        <SectionPanel
            title={dayFormat.format(day)}
            icon={CalendarClock}
            className="self-start overflow-clip"
        >
            {events.length > 0 && (
                <ul className="relative -mx-4 grid min-w-0 gap-2 px-4 motion-safe:animate-[plan-in_0.18s_var(--ease-panel)] sm:-mx-5 sm:px-5 @min-[44rem]/calendar:max-h-[max(15rem,calc(100dvh-19rem))] @min-[44rem]/calendar:overflow-y-auto">
                    {events.map((event) => {
                        const live =
                            !event.allDay &&
                            isSameDay(day, now) &&
                            Date.parse(event.startsAt) <= now.getTime() &&
                            now.getTime() < Date.parse(event.endsAt);
                        const reminders = [
                            formatReminder("You", event.operatorReminderAt, day),
                            formatReminder("Mira", event.miraReminderAt, day),
                        ]
                            .filter(Boolean)
                            .join(" / ");
                        return (
                            <li key={event.id} className="min-w-0">
                                <button
                                    id={`event-${event.id}`}
                                    className={
                                        "group/event flex w-full min-w-0 cursor-pointer items-start gap-2 rounded-xl border p-3 text-left transition-colors hover:bg-white/8 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none " +
                                        (live
                                            ? "border-accent-400/25 bg-linear-to-r from-accent-500/15 to-accent-400/4 shadow-[inset_3px_0_var(--color-accent-400)]"
                                            : "border-white/8 bg-white/3")
                                    }
                                    onClick={() => onSelect(event)}
                                >
                                    <span className="min-w-0 flex-1">
                                        <span
                                            className={
                                                "flex flex-wrap items-center gap-x-2 gap-y-1 text-xs font-semibold tabular-nums " +
                                                (event.allDay
                                                    ? "text-teal-300"
                                                    : "text-accent-300")
                                            }
                                        >
                                            {calendarEventTime(event)}
                                            {(next === event || live) && (
                                                <span
                                                    className={
                                                        "inline-flex items-center gap-1.5 rounded-md px-1.5 py-0.5 text-xs " +
                                                        (live
                                                            ? "bg-accent-400/20 text-accent-100"
                                                            : "bg-white/8 text-primary-200")
                                                    }
                                                >
                                                    {live && (
                                                        <span
                                                            aria-hidden="true"
                                                            className="size-1.5 rounded-full bg-accent-300"
                                                        />
                                                    )}
                                                    {live ? "Now" : "Next"}
                                                </span>
                                            )}
                                        </span>
                                        <span className="mt-1 block font-semibold wrap-anywhere text-primary-50">
                                            {event.title}
                                        </span>
                                        {event.maintenance && (
                                            <span className="mt-1 flex items-start gap-1.5 text-sm wrap-anywhere text-primary-300">
                                                <Wrench
                                                    size={13}
                                                    className="mt-1 shrink-0"
                                                    aria-hidden="true"
                                                />
                                                <span>
                                                    {event.createdBy === "system"
                                                        ? "Automatic maintenance"
                                                        : "Maintenance"}{" "}
                                                    ·{" "}
                                                    {maintenanceSummary(
                                                        event.maintenance
                                                    )}
                                                </span>
                                            </span>
                                        )}
                                        {event.location && (
                                            <span className="mt-1 flex items-baseline gap-1.5 text-sm wrap-anywhere text-primary-300">
                                                <MapPin
                                                    size={13}
                                                    className="mt-1 shrink-0 self-start"
                                                    aria-hidden="true"
                                                />
                                                {event.location}
                                            </span>
                                        )}
                                        {event.notes && (
                                            <span className="mt-1 line-clamp-2 text-sm wrap-anywhere text-primary-400">
                                                {event.notes}
                                            </span>
                                        )}
                                        {reminders && (
                                            <span className="mt-2 flex items-start gap-1.5 text-xs leading-5 text-primary-300">
                                                <Bell
                                                    size={13}
                                                    className="mt-0.5 shrink-0"
                                                    aria-hidden="true"
                                                />
                                                <span>
                                                    <span className="sr-only">
                                                        Reminders:{" "}
                                                    </span>
                                                    {reminders}
                                                </span>
                                            </span>
                                        )}
                                    </span>
                                    <OpenArrow className="mt-0.5 text-primary-400 group-hover/event:text-accent-300 group-focus-visible/event:text-accent-300" />
                                </button>
                            </li>
                        );
                    })}
                </ul>
            )}
            {query.isPending && <LoadingState label="Loading calendar…" />}
            {query.isSuccess && !query.hasNextPage && events.length === 0 && (
                <EmptyState message="No events scheduled for this day." />
            )}
            <InfiniteScrollTrigger
                itemCount={query.data?.pages.length ?? 0}
                {...listContinuation(query, "Loading more events…")}
            />
        </SectionPanel>
    );
}
