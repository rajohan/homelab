import type { ScheduleSummary } from "@homelab/contracts/operations";
import { describeSchedule } from "@homelab/contracts/schedules";
import { Inspector } from "@homelab/ui";

import { JobHistory } from "./JobHistory";
import { jobIcon } from "./jobIcon";

/**
 * Inspect one schedule's run history alongside the current cadence.
 * @returns The selected schedule and a single scrolling region for its runs.
 */
export function ScheduleHistory({
    schedule,
    onClose,
}: {
    readonly schedule: ScheduleSummary;
    readonly onClose: () => void;
}) {
    return (
        <Inspector
            compactTitle="Schedule"
            icon={jobIcon(schedule.action)}
            returnTo="schedules"
            description={describeSchedule(schedule.schedule)}
            listSort
            title={schedule.label}
            onClose={onClose}
        >
            <JobHistory action={schedule.action} view="all" embedded />
        </Inspector>
    );
}
