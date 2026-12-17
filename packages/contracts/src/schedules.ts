import type { ToolContracts } from "./generated/tools";
export type ScheduleConfiguration =
    ToolContracts["ops_schedules_update"]["input"]["schedule"];

/**
 * Format a duration without rounding away the seconds or showing decimal minutes.
 * @param seconds - Whole seconds in the interval or run limit.
 * @returns Minutes and seconds with zero units omitted.
 */
export function describeDuration(seconds: number) {
    const minutes = Math.floor(seconds / 60);
    const remainder = seconds % 60;
    if (!minutes) return `${seconds} s`;
    return remainder ? `${minutes} min ${remainder} s` : `${minutes} min`;
}

/**
 * Describe a schedule without duplicating cadence presentation across views.
 * @param schedule - The validated stored configuration.
 * @returns A human-readable description using the shared system clock.
 */
export function describeSchedule(schedule: ScheduleConfiguration): string {
    if (schedule.kind === "daily") return `Daily at ${schedule.time}`;
    if (schedule.kind === "cron") {
        // Only expand exact daily times. Leave day rules, ranges and steps intact.
        const fields = schedule.expression.trim().split(/\s+/);
        const [minute, hours] = fields;
        if (
            minute &&
            hours &&
            fields.slice(2).join(" ") === "* * *" &&
            /^[0-5]?\d$/.test(minute) &&
            /^\d{1,2}(,\d{1,2})*$/.test(hours)
        ) {
            const values = [...new Set(hours.split(",").map(Number))];
            if (values.length <= 4 && values.every((hour) => hour < 24)) {
                const times = values
                    .toSorted((a, b) => a - b)
                    .map(
                        (hour) =>
                            String(hour).padStart(2, "0") + ":" + minute.padStart(2, "0")
                    );
                return "Daily at " + new Intl.ListFormat("en").format(times);
            }
        }
        return "Cron · " + schedule.expression;
    }
    const minutes = Math.floor(schedule.intervalSeconds / 60);
    if (schedule.intervalSeconds % 60)
        return `Every ${describeDuration(schedule.intervalSeconds)}`;
    // An elapsed interval is not tied to wall-clock time across daylight saving changes.
    if (minutes > 0 && minutes % 60 === 0)
        return minutes === 60 ? "Every hour" : `Every ${minutes / 60} hours`;
    return minutes === 1 ? "Every minute" : `Every ${minutes} minutes`;
}
