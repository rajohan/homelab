import type { ToolContracts } from "./generated/tools";
export type MiraComputerSummary = ToolContracts["computers_list"]["output"][number];
export type MiraComputerAccessSummary =
    ToolContracts["computers_access_list"]["output"][number];
export type MiraComputerScope = NonNullable<MiraComputerAccessSummary["scope"]>;
export type MiraComputerAccessRequest =
    ToolContracts["computers_access_request"]["input"];
