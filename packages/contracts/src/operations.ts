import * as v from "valibot";

import type { ToolContracts } from "./generated/tools";

export { capabilityDetails, type Capability } from "./permissions";
export {
    describeDuration,
    describeSchedule,
    type ScheduleConfiguration,
} from "./schedules";

export const idSchema = v.pipe(v.string(), v.uuid());

export type AutomationAccount =
    ToolContracts["automation_list"]["output"]["accounts"][number];
export type AutomationCredential =
    ToolContracts["automation_list"]["output"]["credentials"][number];
export type ScheduleSummary =
    ToolContracts["ops_schedules_list"]["unpagedOutput"][number];
export type JobSummary = ToolContracts["ops_jobs_list"]["unpagedOutput"]["runs"][number];
export type JobState = JobSummary["state"];
