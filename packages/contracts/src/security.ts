import type { ToolContracts } from "./generated/tools";

export type SecurityOverview = ToolContracts["ops_security_overview"]["unpagedOutput"];
export type EdgeRequestPage = ToolContracts["ops_security_requests"]["unpagedOutput"];
export type EdgeRequest = EdgeRequestPage["entries"][number];
export type RouterReport = ToolContracts["ops_security_router"]["unpagedOutput"];
export type SecurityStatus = NonNullable<SecurityOverview["status"]>;
export type SecurityChange = NonNullable<SecurityOverview["change"]>;
export type SecurityRequest = ToolContracts["ops_security_control"]["input"]["change"];
