import { ChevronDown, CircleAlert, CloudOff, Locate, Unplug } from "lucide-react";
import { useState } from "react";

import { ScrollList } from "../ScrollList/ScrollList";
import {
    availabilityDuration,
    type AvailabilityGap,
    availabilityInterval,
} from "./availability";

/**
 * Link failed or missing observations to the selected resource's existing chart.
 * @param props - Affected intervals, their resolution and the chart selection callback.
 * @returns A keyboard-accessible virtual list in the parent scrollport, without an empty heading in a clean period.
 */
export function AvailabilityGaps({
    rows,
    compact,
    size,
    onInspect,
}: {
    readonly compact: boolean;
    readonly rows: readonly AvailabilityGap[];
    readonly size: number;
    readonly onInspect: (index: number) => void;
}) {
    const [open, setOpen] = useState(false);
    const grouped = size >= 1440;
    const minutesLabel = rows.some((row) => row.unknown > 0)
        ? "Interruptions and gaps"
        : "Interruptions";
    const label = grouped ? "Affected intervals" : minutesLabel;
    const heading = (
        <>
            <CircleAlert
                aria-hidden="true"
                size={16}
                className="shrink-0 text-primary-400"
            />
            <span className="min-w-0 wrap-anywhere">{label}</span>
            <span className="text-xs text-primary-400 tabular-nums">{rows.length}</span>
        </>
    );
    return (
        <div className="min-w-0 space-y-2 border-t border-primary-700 pt-3">
            {compact ? (
                <h4>
                    <button
                        type="button"
                        aria-expanded={open}
                        onClick={() => setOpen(!open)}
                        className="flex min-h-11 w-full items-center gap-2 rounded-lg px-2 text-start text-sm font-medium transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                    >
                        {heading}
                        <ChevronDown
                            aria-hidden="true"
                            size={16}
                            className={
                                "ms-auto shrink-0 text-primary-400 motion-safe:transition-transform " +
                                (open ? "rotate-180" : "")
                            }
                        />
                    </button>
                </h4>
            ) : (
                <h4 className="flex items-center gap-2 text-sm font-medium">{heading}</h4>
            )}
            {(!compact || open) && (
                <>
                    {grouped && (
                        <p className="text-xs text-primary-400">
                            {size === 1440 ? "24-hour totals" : "5-day totals"}
                        </p>
                    )}
                    <ScrollList
                        label={label}
                        rows={rows}
                        getKey={(gap) => String(gap.end)}
                        itemClassName="border-t border-white/9 pb-0 [&:nth-child(2)]:border-0"
                        renderItem={(gap) => (
                            <button
                                type="button"
                                onClick={() => onInspect(gap.index)}
                                className="group grid w-full min-w-0 grid-cols-[minmax(0,1fr)_auto] items-center gap-2 px-2 py-2.5 text-left text-xs tabular-nums transition-colors hover:bg-white/5 focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-accent-300 motion-reduce:transition-none"
                            >
                                <span className="grid min-w-0 grid-cols-[minmax(0,1fr)_min(48%,7.5rem)] items-center gap-2 @min-[34rem]/timeline:grid-cols-[minmax(0,1fr)_auto]">
                                    <span className="leading-relaxed wrap-anywhere text-primary-200">
                                        {availabilityInterval(
                                            gap,
                                            grouped ? "dates" : "full"
                                        )}
                                    </span>
                                    <span className="flex min-w-0 flex-col gap-x-3 gap-y-1 @min-[34rem]/timeline:flex-row">
                                        {gap.failed > 0 && (
                                            <span className="inline-flex min-w-0 items-center gap-1 wrap-anywhere text-rose-300 [&>svg]:shrink-0">
                                                <CircleAlert
                                                    size={13}
                                                    aria-hidden="true"
                                                />
                                                Failed {availabilityDuration(gap.failed)}
                                            </span>
                                        )}
                                        {gap.missed > 0 && (
                                            <span className="inline-flex min-w-0 items-center gap-1 wrap-anywhere text-amber-300 [&>svg]:shrink-0">
                                                <Unplug size={13} aria-hidden="true" />
                                                Missed {availabilityDuration(gap.missed)}
                                            </span>
                                        )}
                                        {gap.unknown > 0 && (
                                            <span className="inline-flex min-w-0 items-center gap-1 wrap-anywhere text-primary-400 [&>svg]:shrink-0">
                                                <CloudOff size={13} aria-hidden="true" />
                                                Unknown{" "}
                                                {availabilityDuration(gap.unknown)}
                                            </span>
                                        )}
                                    </span>
                                </span>
                                <Locate
                                    size={15}
                                    className="text-primary-400 group-hover:text-accent-300 group-focus-visible:text-accent-300"
                                    aria-hidden="true"
                                />
                                <span className="sr-only">Show on timeline</span>
                            </button>
                        )}
                    />
                </>
            )}
        </div>
    );
}
