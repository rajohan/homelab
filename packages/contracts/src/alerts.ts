import type { ToolContracts } from "./generated/tools";

export type Incident =
    ToolContracts["ops_alerts_list"]["unpagedOutput"]["incidents"][number];
export type MonitoringRule = NonNullable<
    ToolContracts["ops_alerts_rules"]["unpagedOutput"]["inventory"]
>["rules"][number];
