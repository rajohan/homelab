import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import { addDays, CalendarDayCount, dayKey, isSameDay, useClock } from "@homelab/ui";

import { calendarEventTime } from "./calendarDays";

const dayFormat = new Intl.DateTimeFormat("en-GB", { weekday: "short" });
const dateFormat = new Intl.DateTimeFormat("en-GB", { dateStyle: "full" });
const clock = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit" });

/** Compare a week of commitments at a glance. Each strip spans real elapsed
 * time between local midnights, including days shortened or extended by DST.
 * @param props - Week start, focus date, appointment lookup and selection handler.
 * @returns Seven day buttons linked to the shared daily agenda.
 */
export function CalendarWeek({
    expanded,
    monday,
    selected,
    appointments,
    onSelect,
    ready,
}: {
    readonly expanded: boolean;
    readonly monday: Date;
    readonly selected: Date;
    readonly appointments: (day: Date) => readonly CalendarEvent[];
    readonly onSelect: (date: Date) => void;
    readonly ready: boolean;
}) {
    const now = useClock("minute");
    return (
        <ol
            aria-label="Week schedule"
            className={
                "grid min-w-0 gap-1" +
                (expanded
                    ? ""
                    : " @max-[44rem]/calendar:grid-cols-7 @max-[44rem]/calendar:gap-0.5")
            }
        >
            {Array.from({ length: 7 }, (_, index) => {
                const day = addDays(monday, index);
                const start = day.setHours(0, 0, 0, 0);
                const end = new Date(start).setHours(24, 0, 0, 0);
                const offsets = (at: number) =>
                    (100 * (Math.min(end, Math.max(start, at)) - start)) / (end - start);
                const today = isSameDay(day, now);
                const picked = isSameDay(selected, day);
                const rows = appointments(day);
                const first =
                    (today &&
                        rows.find(
                            (e) => !e.allDay && Date.parse(e.endsAt) > now.getTime()
                        )) ||
                    rows[0];
                const count = rows.length;
                return (
                    <li key={dayKey(day)} className="min-w-0">
                        <button
                            type="button"
                            aria-pressed={picked}
                            aria-current={today ? "date" : undefined}
                            onClick={() => onSelect(day)}
                            className={
                                "group/day grid w-full min-w-0 cursor-pointer grid-cols-[2.5rem_minmax(0,1fr)] items-center gap-2 rounded-xl px-1 py-2 text-left text-primary-200 transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 aria-pressed:bg-accent-400/10 aria-pressed:ring-1 aria-pressed:ring-accent-400/50 aria-pressed:ring-inset motion-reduce:transition-none @min-[24rem]/period:gap-3 @min-[24rem]/period:px-2" +
                                (expanded
                                    ? ""
                                    : " @max-[44rem]/calendar:grid-cols-1 @max-[44rem]/calendar:gap-1 @max-[44rem]/calendar:px-0 @max-[44rem]/calendar:py-1.5")
                            }
                        >
                            <span className="sr-only">
                                {dateFormat.format(day)} · {count}{" "}
                                {count === 1 ? "event" : "events"}
                            </span>
                            <span
                                aria-hidden="true"
                                className={
                                    "flex flex-col items-center text-xs font-medium " +
                                    (today ? "text-accent-300" : "text-primary-400")
                                }
                            >
                                {dayFormat.format(day)}
                                <span
                                    className={
                                        "mt-0.5 grid size-6 place-items-center rounded-full text-sm font-semibold tabular-nums " +
                                        (today
                                            ? "bg-accent-300 text-black"
                                            : "text-primary-100")
                                    }
                                >
                                    {day.getDate()}
                                </span>
                            </span>
                            {!expanded && (
                                <CalendarDayCount
                                    count={count}
                                    className="@min-[44rem]/calendar:hidden"
                                />
                            )}
                            <span
                                className={
                                    "grid min-w-0 gap-1" +
                                    (expanded ? "" : " @max-[44rem]/calendar:sr-only")
                                }
                            >
                                {first ? (
                                    <>
                                        <span className="truncate text-sm font-medium text-primary-100">
                                            {first.title}
                                        </span>
                                        <span className="flex min-w-0 items-baseline justify-between gap-x-2 text-xs text-primary-300 tabular-nums">
                                            <span className="min-w-0 wrap-anywhere">
                                                {calendarEventTime(first)}
                                            </span>
                                            {count > 1 && (
                                                <span
                                                    aria-hidden="true"
                                                    className="shrink-0 font-medium text-accent-300"
                                                >
                                                    +{count - 1}
                                                </span>
                                            )}
                                        </span>
                                    </>
                                ) : (
                                    <span className="text-xs text-primary-400">
                                        {ready ? "No events" : "—"}
                                    </span>
                                )}
                                <span
                                    aria-hidden="true"
                                    className="relative mt-0.5 h-1 rounded-sm bg-white/7"
                                >
                                    {rows.map((e) => {
                                        const from = e.allDay
                                            ? 0
                                            : offsets(Date.parse(e.startsAt));
                                        const until = e.allDay
                                            ? 100
                                            : offsets(Date.parse(e.endsAt));
                                        return (
                                            <span
                                                key={e.id}
                                                title={
                                                    calendarEventTime(e) + " · " + e.title
                                                }
                                                className={
                                                    "absolute inset-y-0 min-w-px rounded-sm transition-colors motion-reduce:transition-none " +
                                                    (e.allDay
                                                        ? "bg-teal-400/45"
                                                        : "bg-accent-400/80 group-hover/day:bg-accent-300")
                                                }
                                                style={{
                                                    left: from + "%",
                                                    width: until - from + "%",
                                                }}
                                            />
                                        );
                                    })}
                                    {today && (
                                        <span
                                            title={"Now · " + clock.format(now)}
                                            className="absolute -top-0.5 -bottom-0.5 w-0.5 -translate-x-1/2 rounded bg-white shadow-sm"
                                            style={{ left: offsets(now.getTime()) + "%" }}
                                        />
                                    )}
                                </span>
                            </span>
                        </button>
                    </li>
                );
            })}
        </ol>
    );
}
