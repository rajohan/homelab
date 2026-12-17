import { ChevronLeft, ChevronRight } from "lucide-react";
import { type KeyboardEvent, useLayoutEffect, useRef, useState } from "react";

import { useClock } from "../../hooks/useClock";
import {
    addDays,
    addMonths,
    gridStart,
    isSameDay,
    isSameMonth,
    startOfMonth,
} from "../../lib/calendarDate";
import { cn } from "../../lib/classNames";
import { IconButton } from "../Button/IconButton";
import { CalendarDayCount } from "./CalendarDayCount";

const weekdays = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const fullDate = new Intl.DateTimeFormat("en-GB", { dateStyle: "full" });
const monthName = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" });

function destination(event: KeyboardEvent, day: Date) {
    const offset = (day.getDay() + 6) % 7;
    switch (event.key) {
        case "ArrowLeft": {
            return addDays(day, -1);
        }
        case "ArrowRight": {
            return addDays(day, 1);
        }
        case "ArrowUp": {
            return addDays(day, -7);
        }
        case "ArrowDown": {
            return addDays(day, 7);
        }
        case "Home": {
            return addDays(day, -offset);
        }
        case "End": {
            return addDays(day, 6 - offset);
        }
        case "PageUp": {
            return addMonths(day, event.shiftKey ? -12 : -1);
        }
        case "PageDown": {
            return addMonths(day, event.shiftKey ? 12 : 1);
        }
        default: {
            return null;
        }
    }
}

/** Shared Monday-first grid. Keyboard focus and the selected date are independent.
 * @param props - Local selection, optional lower bound and optional agenda integration.
 * @returns A single-tab-stop date grid with month controls when used in a popover.
 */
export function MonthGrid({
    selected,
    onSelect,
    minimumDate,
    month,
    appointments,
}: {
    readonly selected: Date;
    readonly onSelect: (date: Date) => void;
    readonly minimumDate?: Date | undefined;
    readonly month?: Date;
    readonly appointments?: (date: Date) => readonly { title: string }[];
}) {
    const minimum = minimumDate && new Date(minimumDate);
    minimum?.setHours(0, 0, 0, 0);
    const initial = minimum && selected < minimum ? minimum : selected;
    const [{ cursor, origin }, updateCursor] = useState({
        cursor: initial,
        origin: initial,
    });
    const setCursor = (date: Date) => updateCursor({ cursor: date, origin: initial });
    const displayed = startOfMonth(month ?? cursor);
    const fallback = isSameMonth(initial, displayed) ? initial : displayed;
    const active =
        isSameDay(initial, origin) &&
        isSameMonth(cursor, displayed) &&
        (!minimum || cursor >= minimum)
            ? cursor
            : fallback;
    const start = gridStart(displayed);
    const heading = monthName.format(displayed);
    const grid = useRef<HTMLTableElement>(null);
    const moving = useRef(false);
    useLayoutEffect(() => {
        // The route can commit the new month after the local cursor update.
        // Wait for the requested date instead of focusing an old grid cell.
        if (moving.current && isSameDay(cursor, active)) {
            grid.current
                ?.querySelector<HTMLButtonElement>('button[tabindex="0"]')
                ?.focus();
            moving.current = false;
        }
    }, [cursor, active]);
    function navigate(event: KeyboardEvent<HTMLButtonElement>, day: Date) {
        if (event.altKey || event.metaKey || event.ctrlKey) return;
        const next = destination(event, day);
        if (!next) return;
        event.preventDefault();
        const target = minimum && next < minimum ? minimum : next;
        moving.current = true;
        setCursor(new Date(target));
        if (month && !isSameMonth(target, displayed)) onSelect(target);
    }
    const today = useClock("day");
    return (
        <div className="@container/dates min-w-0">
            {!month && (
                <div className="mb-2 flex items-center justify-between gap-1">
                    <IconButton
                        icon={ChevronLeft}
                        label="Previous month"
                        size="sm"
                        disabled={!!minimum && displayed <= startOfMonth(minimum)}
                        onClick={() => {
                            const prev = addMonths(active, -1);
                            setCursor(minimum && prev < minimum ? minimum : prev);
                        }}
                    />
                    <strong className="text-sm font-semibold" aria-live="polite">
                        {heading}
                    </strong>
                    <IconButton
                        icon={ChevronRight}
                        label="Next month"
                        size="sm"
                        onClick={() => setCursor(addMonths(active, 1))}
                    />
                </div>
            )}
            <table
                ref={grid}
                role="grid"
                aria-label={heading}
                className="w-full table-fixed border-collapse text-center"
            >
                <thead>
                    <tr>
                        {weekdays.map((name) => (
                            <th
                                key={name}
                                scope="col"
                                className="pb-2 text-xs font-medium text-primary-400"
                            >
                                {name}
                            </th>
                        ))}
                    </tr>
                </thead>
                <tbody>
                    {Array.from({ length: 6 }, (_, week) => (
                        <tr key={week}>
                            {weekdays.map((name, i) => {
                                const day = addDays(start, week * 7 + i);
                                const entries = appointments?.(day) ?? [];
                                const current = isSameDay(today, day);
                                const chosen = isSameDay(selected, day);
                                const outside = !isSameMonth(day, displayed);
                                const count = entries.length;
                                return (
                                    <td
                                        key={name}
                                        aria-selected={chosen}
                                        className={
                                            appointments
                                                ? "border-t border-primary-700/65 p-0.5 align-top"
                                                : "p-0.5"
                                        }
                                    >
                                        <button
                                            type="button"
                                            tabIndex={isSameDay(day, active) ? 0 : -1}
                                            aria-label={
                                                fullDate.format(day) +
                                                (count
                                                    ? ", " +
                                                      count +
                                                      (count === 1 ? " event" : " events")
                                                    : "")
                                            }
                                            title={
                                                count
                                                    ? entries
                                                          .map((entry) => entry.title)
                                                          .join("\n")
                                                    : undefined
                                            }
                                            aria-current={current ? "date" : undefined}
                                            disabled={!!minimum && day < minimum}
                                            className={cn(
                                                "flex w-full min-w-0 cursor-pointer flex-col items-center gap-1 rounded-lg text-sm tabular-nums outline-offset-[-2px] transition-colors focus-visible:outline-2 focus-visible:outline-accent-300 disabled:cursor-not-allowed disabled:opacity-40 motion-reduce:transition-none",
                                                appointments
                                                    ? "h-11 gap-0.5 pt-1 @min-[39rem]/dates:h-[clamp(4.5rem,calc((100dvh-27rem)/6),6rem)] @min-[39rem]/dates:gap-1"
                                                    : "h-9 justify-center",
                                                outside
                                                    ? "text-primary-400"
                                                    : "text-primary-100",
                                                chosen
                                                    ? "bg-accent-400/15 text-accent-200 ring-1 ring-accent-400/65 ring-inset"
                                                    : "hover:enabled:bg-primary-800"
                                            )}
                                            onKeyDown={(e) => navigate(e, day)}
                                            onClick={() => {
                                                moving.current = outside;
                                                setCursor(day);
                                                onSelect(day);
                                            }}
                                        >
                                            <span
                                                className={cn(
                                                    "inline-grid size-6 place-content-center rounded-full font-medium",
                                                    current && "bg-accent-300 text-black"
                                                )}
                                            >
                                                {day.getDate()}
                                            </span>
                                            {count > 0 && (
                                                <>
                                                    <CalendarDayCount
                                                        count={count}
                                                        className="@min-[39rem]/dates:hidden"
                                                    />
                                                    <span
                                                        aria-hidden="true"
                                                        className="hidden w-full min-w-0 flex-col items-center gap-0.5 px-1 text-xs leading-4 @min-[39rem]/dates:flex"
                                                    >
                                                        <span className="w-full min-w-0 truncate rounded border-s-2 border-accent-400/70 bg-accent-400/10 px-1 text-accent-200">
                                                            {entries[0]?.title}
                                                        </span>
                                                        {count > 1 && (
                                                            <span className="shrink-0 text-xs leading-4 font-medium text-primary-300">
                                                                +{count - 1}
                                                            </span>
                                                        )}
                                                    </span>
                                                </>
                                            )}
                                        </button>
                                    </td>
                                );
                            })}
                        </tr>
                    ))}
                </tbody>
            </table>
        </div>
    );
}
