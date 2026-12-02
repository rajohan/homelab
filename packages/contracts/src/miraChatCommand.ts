/** Owner-visible evidence from an observed command in a manual chat. */
export interface MiraChatCommand {
    /** Absent on historical shell receipts. */
    kind?: "search" | "tool";
    text: string;
    target: string;
    exitCode: number | null;
    hasOutput: boolean;
    truncated: boolean;
    withheld: boolean;
}

/** Retained, bounded streams and any combined or harness log. */
export interface MiraChatCommandOutput {
    stdout: string;
    stderr: string;
    log: string;
}

const toolNames: Readonly<Record<string, string>> = {
    mira_calendar_get: "Read calendar event",
    mira_calendar_list: "List calendar events",
    mira_calendar_create: "Create calendar event",
    mira_calendar_update: "Update calendar event",
    mira_calendar_delete: "Delete calendar event",
    mira_tasks_list: "Find tasks",
    mira_task_read: "Read task",
    mira_task_create: "Create task",
    mira_task_update: "Update task",
    mira_task_progress: "Add task progress",
    mira_task_progress_list: "Read task progress",
    mira_history_search: "Search chat history",
    mira_history_read: "Read earlier message",
    mira_conversation_history: "Read conversation history",
    mira_runs_list: "List runs",
    mira_reports_list: "Find reports",
    mira_report_create: "Create report",
    mira_memory_list: "Find memories",
    mira_memory_create: "Save memory",
    mira_memory_update: "Update memory",
    mira_memory_delete: "Delete memory",
    mira_controls_list: "List controls",
    mira_dashboard_state: "Inspect dashboard state",
    mira_browser_input: "Send browser input",
    mira_browser_navigate: "Navigate browser",
    mira_browser_wait: "Check browser readiness",
    mira_browser_close: "Release browser tabs",
    mira_computer_observe: "Inspect screen",
    mira_computer_input: "Send computer input",
    mira_live_assistance_finish: "Finish live assistance",
    mira_homelab_targets: "List hosts",
    mira_homelab_inspect: "Inspect host",
    mira_homelab_command: "Run host command",
    mira_homelab_resume: "Resume host command",
    mira_request_user_input: "Ask a question",
    mira_code_workspace_open: "Open workspace on Main",
    mira_code_workspace_snapshot: "Capture workspace changes",
    mira_skill_update_plan: "Prepare skill update",
    mira_dependency_package: "Verify dependency package",
    mira_improvement_status: "Check improvement status",
    mira_improvement_submit: "Submit improvement",
    mira_skills_list: "List skills",
    mira_skill_read: "Read skill",
    mira_github_create_pr: "Request pull request",
    mira_github_publications: "List GitHub publications",
    mira_github_work: "List pull requests",
    mira_github_pull_request: "Read pull request",
    mira_github_file: "Read repository file",
    mira_github_tree: "List repository files",
    mira_mail_list: "List inbox messages",
    mira_mail_read: "Read email",
    mira_mail_reply: "Request email reply",
    mira_mail_send: "Request email delivery",
    mira_mail_deliveries: "Check email deliveries",
    mira_mail_attachment_import: "Import email attachment",
    mira_file_create: "Create chat file",
    mira_attachment_read: "Read chat attachment",
    mira_herenow_account: "Inspect here.now account",
    mira_herenow_site: "Inspect here.now site",
    mira_herenow_sites: "List here.now sites",
    mira_herenow_publish: "Request site publication",
    mira_herenow_publications: "Check site publications",
    mira_moltbook_activity: "Read Moltbook activity",
    mira_moltbook_comments: "Read Moltbook comments",
    mira_moltbook_feed: "Read Moltbook feed",
    mira_moltbook_post: "Read Moltbook post",
    mira_moltbook_profile: "Read Moltbook profile",
    mira_moltbook_publish: "Request Moltbook publication",
    mira_moltbook_submissions: "Check Moltbook submissions",
    mira_dashboard_access: "Check dashboard access",
    mira_dashboard_read: "Read dashboard data",
    mira_dashboard_request: "Request dashboard action",
    mira_dashboard_publish_inventory: "Publish host inventory",
    mira_browser_open: "Open browser",
    mira_browser_observe: "Inspect page",
    mira_browser_download: "Save browser file to chat",
    mira_browser_tabs: "Manage browser tabs",
    mira_computer_wait: "Request computer access",
    mira_code_executions: "Code activity",
    mira_code_result: "Code result",
    mira_code_run: "Run code",
    mira_code_check: "Check code",
    mira_code_edit: "Edit code",
    mira_code_read_sources: "Read source",
    mira_workspace_assign: "Assign project files",
    mira_workspace_read: "Read assigned files",
    mira_workspace_edit: "Edit assigned file",
};

/**
 * Name shared code tools without implying which execution target they use.
 * @param tool - Durable tool key, retained unchanged in receipts and approvals.
 * @returns A display label independent of Main or Daytona selection.
 */
export function toolLabel(tool: string): string {
    return toolNames[tool] ?? tool.replace(/^mira_/, "").replaceAll("_", " ");
}
