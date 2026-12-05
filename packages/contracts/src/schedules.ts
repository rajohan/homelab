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
    if (schedule.kind === "cron") return `Cron: ${schedule.expression}`;
    return `Every ${schedule.intervalSeconds / 60} minutes`;
}
