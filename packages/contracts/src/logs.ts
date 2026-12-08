import type { ToolContracts } from "./generated/tools";

export type LogCursor = ToolContracts["ops_applications_logs"]["input"]["cursor"];
export type LogEntry =
    ToolContracts["ops_applications_logs"]["unpagedOutput"]["entries"][number];
export type LogSource =
    ToolContracts["ops_logs_sources"]["unpagedOutput"]["sources"][number];
export type CollectedLogQuery = ToolContracts["ops_logs_query"]["input"];
export type CollectedLogEntry =
    ToolContracts["ops_logs_query"]["unpagedOutput"]["entries"][number];
