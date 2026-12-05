import type { ToolContracts } from "./generated/tools";

export type MiraSkillId = ToolContracts["mira_skills_read"]["input"]["id"];
export type MiraSkillSummary =
    ToolContracts["mira_skills_list"]["operatorOutput"][number];
export type MiraSkillDocument = ToolContracts["mira_skills_read"]["output"];
