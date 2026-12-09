import { mutation, query } from "./mcp";

export const miraChat = {
    files: {
        list: query("mira_files_list"),
        metadata: query("mira_files_metadata"),
    },
    status: query("mira_runtime_status"),
    models: query("mira_runtime_models"),
    defaultModel: mutation("mira_runtime_default"),
    chatFiles: query("mira_files_changes"),
    subagents: query("mira_activity_subagents"),
    subagent: query("mira_activity_subagent"),
    activity: query("mira_activity_list"),
    activityCommand: query("mira_activity_output"),
    conversations: {
        settings: mutation("mira_runtime_settings"),
        list: query("mira_conversations_list"),
        create: mutation("mira_conversations_create"),
        read: query("mira_conversations_read"),
        rename: mutation("mira_conversations_rename"),
        change: mutation("mira_conversations_change"),
        send: mutation("mira_chat_send"),
    },
    runs: {
        read: query("mira_runs_read"),
        list: query("mira_runs_list"),
        cancel: mutation("mira_runs_cancel"),
    },
};
