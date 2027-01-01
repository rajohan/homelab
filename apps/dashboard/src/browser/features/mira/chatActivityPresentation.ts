import { toolLabel } from "@homelab/contracts/miraChatCommand";
import {
    BookOpen,
    Braces,
    Check,
    CircleAlert,
    CircleCheck,
    CircleDot,
    CodeXml,
    FilePenLine,
    FileSearch,
    FolderOpen,
    GitFork,
    Globe,
    Image,
    ListChecks,
    MessageSquareText,
    Monitor,
    MousePointer2,
    Network,
    NotebookPen,
    PanelTop,
    Search,
    Server,
    ShieldCheck,
    Terminal,
    UsersRound,
    Wrench,
} from "lucide-react";

import type { api } from "../../api/client";
import { jobStatusLabels } from "./statusTone";

export type ActivityRow = Awaited<
    ReturnType<typeof api.mira.activity.query>
>["rows"][number];

const web = {
    web_search: ["Searching the web", "Searched the web"],
    web_open: ["Opening page", "Opened page"],
    web_find: ["Searching page", "Searched page"],
} as const;

const actions: Readonly<Record<string, readonly [string, string]>> = {
    ...web,
    image_view: ["Viewing image", "Viewed image"],
    read_file: ["Reading file", "Read file"],
    search_files: ["Searching files", "Searched files"],
    list_files: ["Listing files", "Listed files"],
    mira_checkout_read: ["Reading file", "Read file"],
    mira_checkout_search: ["Searching files", "Searched files"],
    mira_skills_read: ["Reading skill", "Read skill"],
    mira_github_file: ["Reading repository file", "Read repository file"],
    mira_attachment_read: ["Reading attachment", "Read attachment"],
    mira_workspace_read: ["Reading assigned files", "Read assigned files"],
    mira_code_read_sources: ["Reading source", "Read source"],
    mira_browser_observe: ["Inspecting page", "Inspected page"],
    mira_computer_observe: ["Inspecting screen", "Inspected screen"],
    mira_computer_input: ["Using computer", "Computer input"],
    mira_computer_wait: ["Checking PC access", "Checked PC access"],
    mira_agents_delegate: ["Delegating", "Delegated"],
    mira_collaborate: ["Consulting partner", "Exchanged findings"],
    mira_wait: ["Waiting", "Wait finished"],
    mira_request_user_input: ["Asking a question", "Answered"],
};

const icons: Readonly<Record<string, typeof Globe>> = {
    web_search: Search,
    web_open: Globe,
    web_find: FileSearch,
    image_view: Image,
    image_generation: Image,
    mira_images_generate: Image,
    command_execution: Terminal,
    mira_checkout_exec: Terminal,
    mira_checkout_network: Terminal,
    mira_homelab_command: Terminal,
    search_files: FileSearch,
    list_files: FolderOpen,
    mira_checkout_search: FileSearch,
    mira_checkout_write: FilePenLine,
    mira_checkout_edit: FilePenLine,
    apply_patch: FilePenLine,
    mira_github_file: BookOpen,
    read_file: BookOpen,
    mira_browser_observe: PanelTop,
    mira_computer_observe: Monitor,
    mira_computer_input: MousePointer2,
    mira_computer_wait: Monitor,
    mira_browser_navigate: Globe,
    guidance_received: MessageSquareText,
    task_update_received: MessageSquareText,
    flow_completed: CircleCheck,
    flow_blocked: CircleAlert,
    review_changes: CircleAlert,
    review_started: ShieldCheck,
    mira_collaborate: UsersRound,
    partner_started: UsersRound,
    partner_ready: UsersRound,
    partner_resumed: UsersRound,
    partner_working: UsersRound,
    partner_replied: MessageSquareText,
    partner_switched: UsersRound,
    partner_unavailable: CircleAlert,
    partner_interrupted: CircleAlert,
    review_approved: ShieldCheck,
    run_started: CircleDot,
    assignment_started: GitFork,
    run_finished: CircleCheck,
    assignment_finished: CircleCheck,
    context_compacted: Braces,
    step_started: CircleDot,
    plan_completed: Check,
};

/** Name a live operation only while it is underway.
 * @param tool - The identifier emitted by the provider or Homelab.
 * @returns A short verb or the tool's regular label.
 */
export function liveAction(tool: string) {
    return actions[tool]?.[0] ?? toolLabel(tool);
}

/** Attribute a recorded event without guessing what an arbitrary command did.
 * @param row - A single event as received from the server.
 * @returns The label, optional visible target and icon used for the event.
 */
export function describeActivity(row: ActivityRow) {
    const { tool, command, state } = row;
    const live = state === "running";
    const code = !!command && !command.kind;
    const search = command?.kind === "search";
    const label = toolLabel(tool);
    const outcome = state === "succeeded" ? actions[tool]?.[1] : undefined;
    let title = live ? liveAction(tool) : (outcome ?? label);
    let detail = row.filePath || "";
    const text = command?.text;
    if (text && !command.withheld && text.startsWith(label + " · "))
        detail = text.slice(label.length + 3);
    else if (search && text && text !== "Web search") detail = text;
    else if (text && text !== label) {
        if (code) {
            title = text;
            detail = command.target;
        } else if (actions[tool]) detail = text;
        else title = text;
    }
    if (!detail && command?.target && !search) detail = command.target;
    if (!detail && !command && row.message && row.message !== title) detail = row.message;
    if (tool === "web_find" && command?.target)
        detail = [detail, command.target].filter(Boolean).join(" · ");
    if (tool === "web_open" && command?.target && !command.withheld)
        detail = command.target;
    if (row.kind === "note") title = "Work note";
    if (tool === "run_finished" || tool === "assignment_finished") {
        const prefix = tool === "run_finished" ? "Run" : "Assignment";
        title = prefix + " " + state.replaceAll("_", " ");
    }
    if (command?.withheld && !code) detail = "Sensitive details withheld";
    let icon = icons[tool];
    if (!icon) {
        if (row.kind === "note") icon = NotebookPen;
        else if (tool.startsWith("plan_")) icon = ListChecks;
        else if (search || tool.endsWith("_search")) icon = Search;
        else if (tool.endsWith("_read") || tool.endsWith("_read_sources"))
            icon = BookOpen;
        else if (code) icon = Terminal;
        else if (tool.startsWith("mira_agents_")) icon = Network;
        else if (tool.startsWith("mira_code_")) icon = CodeXml;
        else if (tool.startsWith("mira_homelab_")) icon = Server;
        else icon = Wrench;
    }
    if (["failed", "interrupted", "needs_attention", "rejected"].includes(state))
        icon = CircleAlert;
    const summary = row.jobStatus
        ? [jobStatusLabels[row.jobStatus], label]
        : [row.kind === "note" ? undefined : title, detail];
    return {
        title,
        detail,
        code,
        search,
        icon,
        summary: summary.filter(Boolean).join(" · "),
    };
}
