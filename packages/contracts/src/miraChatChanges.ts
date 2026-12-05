import type { ToolContracts } from "./generated/tools";

export type MiraChatFileCursor = NonNullable<
    ToolContracts["mira_files_changes"]["output"]["nextCursor"]
>;
export type MiraChatFileEntry =
    ToolContracts["mira_files_changes"]["output"]["rows"][number];
