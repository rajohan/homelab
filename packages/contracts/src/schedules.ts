import type { ToolContracts } from "./generated/tools";
export type ScheduleConfiguration =
    ToolContracts["ops_schedules_update"]["input"]["schedule"];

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
    const seconds = schedule.intervalSeconds % 60;
    if (seconds) return `Every ${minutes} min ${seconds} s`;
    return minutes === 1 ? "Every minute" : `Every ${minutes} minutes`;
}
