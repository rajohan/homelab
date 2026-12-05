import type { ToolContracts } from "./generated/tools";

export type MiraPublication =
    ToolContracts["mira_publications_list"]["output"]["rows"][number];
