import {
    type ResourceAvailability,
    sumAvailabilityCounts,
    trackedAvailabilityMinutes,
} from "@homelab/contracts/infrastructure";

import { formatDateTimeParts } from "../../lib/formatDateTime";

export const availabilityRanges = [
    { value: "hour", label: "1h", minutes: 60, size: 1 },
    { value: "day", label: "24h", minutes: 1440, size: 30 },
    { value: "week", label: "7d", minutes: 10_080, size: 180 },
    { value: "month", label: "30d", minutes: 43_200, size: 1440 },
    { value: "year", label: "1y", minutes: 525_600, size: 7200 },
] as const;
export type AvailabilityPeriod = (typeof availabilityRanges)[number]["value"];

function minuteCounts(data: string, size: number) {
    const counts = [];
    for (let index = 0; index < data.length; index += size) {
        const chunk = data.slice(index, index + size);
        const available = chunk.split("1").length - 1;
        const down = chunk.split("0").length - 1;
        counts.push({ available, observed: available + down });
    }
    return counts;
}

/**
 * Apply the same tracking boundary and collection failure policy to the chart and totals.
 * @param history - Minute observations and longer aggregated windows for one resource.
 * @param range - Period ending at the last completed checkpoint.
 * @returns Ordered intervals, scheduled time and the separate causes of unavailability.
 */
export function availabilitySummary(
    history: ResourceAvailability,
    range: AvailabilityPeriod
) {
    const window = availabilityRanges.find((option) => option.value === range)!;
    const end = Date.parse(history.capturedAt);
    const firstMinute =
        history.firstSampleAt === null
            ? null
            : Math.ceil(Date.parse(history.firstSampleAt) / 60_000);
    // Checkpoints measure the preceding minute. Use (start, end] boundaries
    // so a group of four failed checks spans four minutes on screen.
    const first = end - window.minutes * 60_000;
    const long = range === "month" || range === "year";
    const recent = long
        ? ""
        : history.recentMinutes.slice(-window.minutes).padStart(window.minutes, "?");
    const counts = long ? history.longHistory[range] : minuteCounts(recent, window.size);
    function summarize(
        { available, observed }: { available: number; observed: number },
        at: number,
        size: number
    ) {
        const expected = trackedAvailabilityMinutes(firstMinute, at / 60_000, size);
        const failed = observed - available;
        const absent = Math.max(0, expected - observed);
        const missed = history.monitorUnavailable ? 0 : absent;
        const unknown = absent - missed;
        const before = size - expected;
        return {
            expected,
            up: available,
            failed,
            missed,
            down: failed + missed,
            unknown,
            before,
        };
    }
    const intervals = counts.map((count, index) => {
        const start = first + index * window.size * 60_000;
        const end = start + window.size * 60_000;
        return { start, end, ...summarize(count, end, window.size) };
    });
    const total =
        history.periods.find((row) => row.period === range) ??
        sumAvailabilityCounts(counts);
    const totals = summarize(total, end, window.minutes);
    return {
        window,
        first,
        end,
        long,
        recent,
        intervals,
        totals,
        monitorUnavailable: history.monitorUnavailable,
    };
}

type Summary = ReturnType<typeof availabilitySummary>;

export interface AvailabilityGap {
    start: number;
    end: number;
    failed: number;
    missed: number;
    unknown: number;
    index: number;
}

/**
 * Group adjacent affected minutes without inventing timestamps inside long-term totals.
 * @param summary - Observations for the selected period including its tracking boundary.
 * @returns Newest affected windows first, each linked to its last affected chart interval.
 */
export function availabilityGaps(summary: Summary): AvailabilityGap[] {
    const { long, intervals, recent, window, totals, first } = summary;
    if (long)
        return intervals
            .flatMap((row, index) => (row.down || row.unknown ? [{ ...row, index }] : []))
            .toReversed();
    const gaps: AvailabilityGap[] = [];
    let active: AvailabilityGap | undefined;
    for (let minute = totals.before; minute < recent.length; minute++) {
        const reading = recent[minute];
        if (reading === "1") {
            active = undefined;
            continue;
        }
        const timestamp = first + minute * 60_000;
        if (!active) {
            active = {
                start: timestamp,
                end: timestamp,
                failed: 0,
                missed: 0,
                unknown: 0,
                index: 0,
            };
            gaps.push(active);
        }
        active.end = timestamp + 60_000;
        active.index = Math.floor(minute / window.size);
        if (reading === "0") active.failed++;
        else if (summary.monitorUnavailable) active.unknown++;
        else active.missed++;
    }
    return gaps.toReversed();
}

const clockWithZone = new Intl.DateTimeFormat("en-GB", {
    hour: "2-digit",
    minute: "2-digit",
    timeZoneName: "shortOffset",
});

/**
 * Distinguish repeated local minutes on days when the clock changes.
 * @param timestamp - One checkpoint in epoch milliseconds.
 * @returns The local date and a 24-hour clock, with the offset on transition days.
 */
export function availabilityTimeParts(timestamp: number): readonly [string, string] {
    const day = new Date(timestamp);
    const [date, time] = formatDateTimeParts(day);
    day.setHours(0, 0, 0, 0);
    const offset = day.getTimezoneOffset();
    day.setHours(24, 0, 0, 0);
    return [
        date,
        day.getTimezoneOffset() === offset
            ? time.slice(0, 5)
            : clockWithZone.format(timestamp).replace(" ", "\u00A0"),
    ];
}

/** Label an elapsed interval in local time without repeating a common date.
 * @param span - Start boundary and final included checkpoint in epoch milliseconds.
 * @param mode - Include calendar dates, omit them for a single hour, or show only the dates of long-range totals.
 * @returns Compact text for the timeline and its interruption list.
 */
export function availabilityInterval(
    { start, end }: { start: number; end: number },
    mode: "full" | "time" | "dates"
) {
    const [firstDay, firstTime] = availabilityTimeParts(start);
    const [lastDay, lastTime] = availabilityTimeParts(end);
    if (mode === "dates")
        return firstDay === lastDay ? firstDay : firstDay + " – " + lastDay;
    const same = firstDay === lastDay;
    return (
        (mode === "time" && same ? "" : firstDay + " ") +
        firstTime +
        " – " +
        (same ? "" : lastDay + " ") +
        lastTime
    );
}

/** Format precise minutes without rounding away smaller failures in long periods.
 * @param minutes - Whole one-minute observations.
 * @returns A short day, hour and minute count.
 */
export function availabilityDuration(minutes: number) {
    const days = Math.floor(minutes / 1440);
    const hours = Math.floor((minutes % 1440) / 60);
    const rest = minutes % 60;
    return (
        [days && days + "d", hours && hours + "h", rest && rest + "m"]
            .filter(Boolean)
            .join(" ") || "0m"
    );
}
