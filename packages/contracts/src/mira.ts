import {
    taskFields,
    taskProgressFields,
    taskReferenceFields,
    type ToolContracts,
} from "./generated/tools";

export { miraContextLimits } from "./generated/tools";
export const miraTaskStates = taskFields.status.enum;
export const taskReferenceBatchSize = taskReferenceFields.numbers.maxItems;
export const miraProgressMaxLength = taskProgressFields.text.maxLength;
export const miraDefaultChatSettings = {
    model: null,
    effort: null,
    serviceTier: null,
} satisfies MiraChatSettings;

type Transcript = ToolContracts["mira_conversations_read"]["output"];
export type GitTarget = ToolContracts["mira_git_history"]["input"]["target"];
export type GitHistory = ToolContracts["mira_git_history"]["output"];
export type GitEntry = GitHistory["rows"][number];
export type GitPull = NonNullable<ToolContracts["mira_git_result"]["output"]["data"]>;
export type MiraChatSettings = Transcript["conversation"]["settings"];
export type MiraStepTarget = NonNullable<
    ToolContracts["mira_chat_send"]["input"]["target"]
>;
export type MiraMessage = Transcript["messages"][number];
export type MiraReviewReference = NonNullable<MiraMessage["followUp"]>;
export type MiraReviewTarget = NonNullable<
    ToolContracts["mira_chat_send"]["input"]["followUp"]
>;
export type MiraReaction = Transcript["reactions"][number];
export type MiraContext = NonNullable<Transcript["context"]>;
export type MiraRun = NonNullable<Transcript["run"]>;
export type MiraWorkspaceRequest = NonNullable<MiraRun["workspaceRequest"]>;
export type MiraWorkspaceTab = MiraWorkspaceRequest["tab"];
export type MiraConversationCursor = NonNullable<
    ToolContracts["mira_conversations_list"]["output"]["nextCursor"]
>;
export type MiraConversationSummary =
    ToolContracts["mira_conversations_list"]["output"]["rows"][number];
export type MiraRunSummary = ToolContracts["mira_runs_list"]["output"]["rows"][number];
export type MiraDashboardProfile = ToolContracts["mira_agents_dashboard"]["output"];
export type MiraProposal = ToolContracts["mira_proposals_list"]["output"][number];
export type MiraActionCursor = NonNullable<
    ToolContracts["mira_proposals_actions"]["output"]["nextCursor"]
>;
export type TaskProgressNote = ToolContracts["tasks_progress"]["output"]["rows"][number];
export type MiraTaskInput = ToolContracts["tasks_create"]["input"];
export type MiraTask = ToolContracts["tasks_read"]["output"];
export type MiraTaskCursor = NonNullable<
    ToolContracts["tasks_list"]["output"]["nextCursor"]
>;
export type MiraFlow = ToolContracts["mira_flows_list"]["output"][number];
export type MiraAgent = ToolContracts["mira_agents_list"]["output"][number];
export type MiraAgentProfile = ToolContracts["mira_agents_read"]["output"];
export type MiraAgentColor = NonNullable<MiraAgent["color"]>;
export type MiraAgentIcon = NonNullable<MiraAgent["icon"]>;
export type MiraChannel = ToolContracts["mira_channels_list"]["output"][number];
export type MiraMemory = ToolContracts["mira_memory_list"]["output"]["rows"][number];
export type MiraAutomation =
    ToolContracts["mira_automations_list"]["output"]["rows"][number];
export type MiraSchedule = MiraAutomation["schedule"];
export type MiraSwitch = ToolContracts["mira_controls_list"]["output"][number];
export type MiraAttachment = ToolContracts["mira_files_metadata"]["output"][number];
type FileLibrary = ToolContracts["mira_files_list"];
export type MiraFileFilter = FileLibrary["input"];
export type MiraFileSource = NonNullable<MiraFileFilter["source"]>;
export type MiraLibraryFile = FileLibrary["output"]["rows"][number];
export type MiraFileCategory = MiraLibraryFile["category"];
export type MiraFileCounts = NonNullable<FileLibrary["output"]["counts"]>;
export type MiraModel = ToolContracts["mira_runtime_models"]["output"]["models"][number];
export type MiraQuota = ToolContracts["mira_runtime_models"]["output"]["quotas"][number];
