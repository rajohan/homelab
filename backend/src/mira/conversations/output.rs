use super::super::{output::Page, settings::Settings};
use crate::mcp::serialized_schema;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Summary {
    pub id: Uuid,
    title: String,
    version: i32,
    /// The channel the conversation is a thread of.
    channel_id: Option<Uuid>,
    /// The agent the conversation runs as outside a channel, or the leader its thread
    /// started with. None for Mira.
    agent_id: Option<Uuid>,
    archived_at: Option<String>,
    created_at: String,
    pub updated_at: String,
    /// Completed messages from Mira or an agent the operator has not read, counted up to
    /// 100. The operator's own messages never count.
    unread: i64,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Details {
    #[serde(flatten)]
    row: Summary,
    settings: Settings,
    /// The newest message the operator has read. Messages after it are unread.
    read_through: Option<Uuid>,
    /// Who gave the assignment this conversation holds. Such a conversation takes no
    /// messages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    assignment: Option<Assignment>,
    /// Work exists in the Assignments pane. Load the tree only when it is opened.
    has_assignments: bool,
    /// A shortcut only. The detailed Git query checks ownership independently.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    has_git: bool,
}

/// The run that gave a conversation its assignment.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Assignment {
    /// The agent that run answers as, by name. None for Mira.
    by: Option<String>,
    /// The immediate parent conversation when still available to this owner.
    asked_in: Option<Uuid>,
}

/// The unread messages in one group of conversations.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct GroupUnread {
    /// The channel or agent.
    id: Uuid,
    unread: i64,
}

/// The unread messages in the operator's active conversations, each conversation counted
/// up to 100, in all and by where the sidebar lists them.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Unread {
    total: i64,
    /// Chat activity for the minimized launcher. No message content or decisions.
    working: Vec<Uuid>,
    waiting: Vec<Uuid>,
    /// In Mira's own conversations: in no channel and with no agent.
    mira: i64,
    /// In the threads of each channel that has any.
    channels: Vec<GroupUnread>,
    /// In the conversations outside channels of each agent that has any.
    agents: Vec<GroupUnread>,
}

/// A conversation's unread messages once it is marked.
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Marked {
    pub unread: i64,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Next<'a> {
    pub id: Uuid,
    pub updated_at: &'a str,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(in crate::mira) enum Role {
    User,
    Assistant,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum MessageState {
    Queued,
    Streaming,
    Completed,
    Interrupted,
    Failed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum DeliveryState {
    Pending,
    Sending,
    Delivered,
    Continued,
    Stopped,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Delivery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    step: Option<crate::mira::steering::StepReference>,
    run_id: Uuid,
    state: DeliveryState,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Message {
    pub id: Uuid,
    role: Role,
    /// Spoken words are historical context, never proof of approval.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    speech_id: Option<Uuid>,
    /// Written reply presented in this call. Only for grouping the two views in chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    spoken_for: Option<Uuid>,
    state: MessageState,
    content: String,
    created_at: String,
    attachment_ids: Vec<Uuid>,
    /// Review evidence attached by the operator to a new message.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    follow_up: Option<crate::mira::flows::Reference>,
    /// A follow-up sent during a run. Delivered means the provider acknowledged input.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    delivery: Option<Delivery>,
    /// The specialist or delegated helper that wrote the reply. Absent for Mira.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    agent: Option<String>,
    /// The agent that wrote a user message to another agent. The operator's own
    /// messages have none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    sender: Option<String>,
    /// What the operator might send next, on the last part of a completed reply to their
    /// own chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    suggestion: Option<String>,
    /// The fallback model that wrote the reply, on its last part, when the model the turn
    /// chose could not run it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fallback: Option<Fallback>,
}

/// The model that answered in place of the one a turn chose, and the models that could
/// not run the turn, in the order they were tried.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Fallback {
    model: String,
    /// The name people see.
    name: String,
    unavailable: Vec<super::super::runs::Skipped>,
}

/// One emoji given to a message of the conversation, with everyone who gave it.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Reaction {
    /// The message, as the transcript lists it.
    message_id: Uuid,
    emoji: String,
    /// Who gave it, in the order they did.
    reactors: Vec<Reactor>,
}

/// Who gave a reaction.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reactor {
    kind: ReactorKind,
    /// The agent's name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ReactorKind {
    Operator,
    Mira,
    Agent,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Receipt {
    pub(in crate::mira) id: Uuid,
    tool: String,
    state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::mira::follow::JobStatus")]
    job_status: Option<crate::mira::follow::JobStatus>,
    message: Option<String>,
    created_at: String,
    finished_at: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(in crate::mira) enum RunState {
    Queued,
    Running,
    Completed,
    Interrupted,
    Failed,
    NeedsAttention,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Phase {
    Starting,
    Connecting,
    Preparing,
    Compacting,
    Thinking,
    Replying,
    Tool,
    Working,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct RunActivity {
    phase: Phase,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    plan: Vec<crate::mira::runtime::progress::Step>,
    #[serde(skip_serializing_if = "Option::is_none")]
    plan_change: Option<crate::mira::runtime::progress::PlanChange>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step_started_at: Option<String>,
    tool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    thinking: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    thinking_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "i32")]
    thinking_offset: Option<i32>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(
    tag = "tab",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
enum Workspace {
    Browser { id: Uuid, access_id: Uuid },
    Assignments { id: Uuid },
    Git { id: Uuid },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Run {
    pub id: Uuid,
    /// Anchor working controls to this reply when later guidance has arrived.
    reply_id: Uuid,
    /// The public steps and outcomes of this lead's flows. Never include private briefs.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    flows: Vec<super::super::flows::Trace>,
    manual: bool,
    workspace_request: Option<Workspace>,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    /// The partner on this attempt. Absent while working alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    collaboration_model: Option<String>,
    settings_resolved: bool,
    conversation_id: Uuid,
    automation_id: Option<Uuid>,
    task_id: Option<Uuid>,
    /// The name of the agent the run answers as. None for Mira.
    agent: Option<String>,
    activity: Option<RunActivity>,
    state: RunState,
    cancel_requested: bool,
    message: Option<String>,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Transcript {
    pub conversation: Details,
    pub tools: Vec<Receipt>,
    pub messages: Vec<Message>,
    /// The emoji given to the conversation's messages, not only this page's, so that
    /// every message shown keeps its reactions current: at most 1000, the latest
    /// messages' first.
    pub reactions: Vec<Reaction>,
    pub run: Option<Run>,
    /// How full the model's context was in the latest turn that reported it.
    pub context: Option<Context>,
    pub next_cursor: Option<Uuid>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Context {
    /// Identifies the measurement even if the operator has switched models.
    run_id: Uuid,
    model: Option<String>,
    reported_at: Option<String>,
    /// The override sent to the provider at the start of this run, if any.
    compact_at: Option<i64>,
    input_tokens: Option<i64>,
    output_tokens: Option<i64>,
    cached_input_tokens: Option<i64>,
    /// Tokens the conversation held in the last model request.
    tokens: i64,
    /// The model's context window in tokens, when the runtime reports one.
    window: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Counted {
    /// Total matching conversations, including automatic task archives.
    pub count: i64,
    /// The subset last archived automatically on task completion.
    pub task_count: i64,
}

/// Where a conversation is once it has moved.
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Moved {
    pub version: i32,
    /// The channel it is a thread of.
    pub channel_id: Option<Uuid>,
    /// The agent that answers it. None for Mira.
    pub agent_id: Option<Uuid>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Shown {
    pub requested: super::Pane,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_workspace_show" => serialized_schema::<Shown>(),
        "mira_conversations_read" => serialized_schema::<Transcript>(),
        "mira_conversations_resume" => serialized_schema::<super::Resume>(),
        "mira_conversations_list" => serialized_schema::<Page<Summary, Next>>(),
        "mira_conversations_count" => serialized_schema::<Counted>(),
        "mira_conversations_unread" => serialized_schema::<Unread>(),
        "mira_conversations_mark_read" | "mira_conversations_mark_unread" => {
            serialized_schema::<Marked>()
        }
        "mira_conversations_file" => serialized_schema::<Moved>(),
        _ => return super::super::history::output_schema(name),
    })
}
