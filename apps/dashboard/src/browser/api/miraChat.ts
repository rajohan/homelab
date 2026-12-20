import { backgroundMutation, mutation, query } from "./mcp";

export const miraChat = {
    files: {
        list: query("mira_files_list"),
        metadata: query("mira_files_metadata"),
    },
    git: {
        history: query("mira_git_history"),
        source: query("mira_git_source"),
        inspect: mutation("mira_git_inspect"),
        result: query("mira_git_result"),
        link: mutation("mira_git_link"),
        unlink: mutation("mira_git_unlink"),
    },
    status: query("mira_runtime_status"),
    models: query("mira_runtime_models"),
    defaultModel: mutation("mira_runtime_default"),
    chatFiles: query("mira_files_changes"),
    activity: query("mira_activity_list"),
    activityCommand: query("mira_activity_output"),
    conversations: {
        settings: mutation("mira_runtime_settings"),
        list: query("mira_conversations_list"),
        resume: query("mira_conversations_resume"),
        count: query("mira_conversations_count"),
        unread: query("mira_conversations_unread"),
        create: mutation("mira_conversations_create"),
        read: query("mira_conversations_read"),
        markRead: mutation("mira_conversations_mark_read"),
        markUnread: mutation("mira_conversations_mark_unread"),
        /** Mark the messages on screen read, which is not the operator's activity. */
        seen: backgroundMutation("mira_conversations_mark_read"),
        rename: mutation("mira_conversations_rename"),
        file: mutation("mira_conversations_file"),
        react: mutation("mira_conversations_react"),
        change: mutation("mira_conversations_change"),
        send: mutation("mira_chat_send"),
    },
    channels: {
        list: query("mira_channels_list"),
        save: mutation("mira_channels_save"),
        delete: mutation("mira_channels_delete"),
    },
    runs: {
        read: query("mira_runs_read"),
        usage: query("mira_runs_usage"),
        list: query("mira_runs_list"),
        cancel: mutation("mira_runs_cancel"),
    },
};
