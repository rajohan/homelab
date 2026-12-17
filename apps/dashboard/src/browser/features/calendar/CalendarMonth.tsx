import type { CalendarEvent } from "@homelab/contracts/miraCalendar";
import {
    addDays,
    Button,
    Card,
    ChoiceBar,
    gridStart,
    HeadingLabel,
    IconButton,
    MonthGrid,
} from "@homelab/ui";
import {
    CalendarCheck,
    CalendarDays,
    CalendarRange,
    ChevronDown,
    ChevronLeft,
    ChevronRight,
    ChevronUp,
} from "lucide-react";
import { useState } from "react";

import { CalendarWeek } from "./CalendarWeek";

const monthFormat = new Intl.DateTimeFormat("en-GB", { month: "long", year: "numeric" });
const weekFormat = new Intl.DateTimeFormat("en-GB", {
    day: "numeric",
    month: "short",
    year: "numeric",
});
const modes = [
    { label: "Month", value: "month", icon: CalendarDays },
    { label: "Week", value: "week", icon: CalendarRange },
] as const;

/** Keep period navigation and keyboard focus in place while changing calendar views.
 * @param props - Selected date, visible period, day index and navigation callbacks.
 * @returns A month grid or a seven-day schedule with the same day selection.
 */
export function CalendarMonth({
    selected,
    month,
    appointments,
    onSelect,
    week,
    ready,
    onView,
    onMove,
}: {
    readonly selected: Date;
    readonly month: Date;
    readonly appointments: (day: Date) => readonly CalendarEvent[];
    readonly week: boolean;
    readonly ready: boolean;
    readonly onSelect: (day: Date) => void;
    readonly onView: (view: "month" | "week") => void;
    readonly onMove: (direction: -1 | 1) => void;
}) {
    const [expanded, setExpanded] = useState(false);
    const mode = week ? "week" : "month";
    const monday = gridStart(selected);
    const title = week
        ? weekFormat.formatRange(monday, addDays(monday, 6))
        : monthFormat.format(month);
    return (
        <Card
            aria-label={title}
            className="@container/period @max-[16rem]/calendar:px-3"
            header={
                <div className="grid min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-x-2 gap-y-2.5 @max-[15rem]/period:gap-x-0 @min-[37rem]/period:grid-cols-[minmax(0,1fr)_auto_auto]">
                    <h2
                        aria-live="polite"
                        className="min-w-0 text-base leading-snug font-semibold tracking-[-0.015em] text-primary-50 @max-[20rem]/period:text-sm"
                    >
                        <HeadingLabel
                            icon={week ? CalendarRange : CalendarDays}
                            className="text-balance @max-[20rem]/period:[&>svg]:hidden"
                        >
                            {title.replace(/\s*–\s*/, "–")}
                        </HeadingLabel>
                    </h2>
                    <div className="flex shrink-0 items-center gap-1">
                        <IconButton
                            size="sm"
                            icon={ChevronLeft}
                            label={"Previous " + mode}
                            onClick={() => onMove(-1)}
                        />
                        <Button
                            title="Today"
                            aria-label="Today"
                            icon={CalendarCheck}
                            size="field"
                            variant="secondary"
                            className="px-3 @max-[23rem]/period:size-11 @max-[23rem]/period:p-0"
                            onClick={() => onSelect(new Date())}
                        >
                            <span className="@max-[23rem]/period:hidden">Today</span>
                        </Button>
                        <IconButton
                            size="sm"
                            icon={ChevronRight}
                            label={"Next " + mode}
                            onClick={() => onMove(1)}
                        />
                    </div>
                    <div className="col-span-full flex min-w-0 items-center gap-1.5 @min-[37rem]/period:col-span-1 @max-[16rem]/period:[&>fieldset_svg]:hidden">
                        <ChoiceBar
                            label="Calendar view"
                            size="field"
                            fullWidth
                            value={mode}
                            options={modes}
                            onChange={onView}
                        />
                        {week && (
                            <IconButton
                                className="@min-[44rem]/calendar:hidden"
                                size="sm"
                                variant="secondary"
                                label={
                                    expanded
                                        ? "Collapse week schedule"
                                        : "Expand week schedule"
                                }
                                icon={expanded ? ChevronUp : ChevronDown}
                                aria-expanded={expanded}
                                onClick={() => setExpanded(!expanded)}
                            />
                        )}
                    </div>
                </div>
            }
        >
            <div className="min-w-0 pt-3">
                {week ? (
                    <CalendarWeek
                        expanded={expanded}
                        monday={monday}
                        selected={selected}
                        appointments={appointments}
                        onSelect={onSelect}
                        ready={ready}
                    />
                ) : (
                    <MonthGrid
                        selected={selected}
                        month={month}
                        onSelect={onSelect}
                        appointments={appointments}
                    />
                )}
            </div>
        </Card>
    );
}
