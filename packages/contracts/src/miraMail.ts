import type { ToolContracts } from "./generated/tools";

export type MiraMailDraft =
    ToolContracts["mira_mail_drafts_list"]["output"]["rows"][number];
