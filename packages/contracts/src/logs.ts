import type { ToolContracts } from "./generated/tools";

export type LogCursor = ToolContracts["ops_applications_logs"]["input"]["cursor"];
export type LogEntry =
    ToolContracts["ops_applications_logs"]["unpagedOutput"]["entries"][number];
