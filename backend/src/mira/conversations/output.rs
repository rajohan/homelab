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
}

/// The run that gave a conversation its assignment.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Assignment {
    /// The agent that run answers as, by name. None for Mira.
    by: Option<String>,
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
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Message {
    pub id: Uuid,
    role: Role,
    state: MessageState,
    content: String,
    created_at: String,
    attachment_ids: Vec<Uuid>,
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

/// Older releases recorded operator instructions in otherwise immutable run history.
pub(in crate::mira) fn outcome_message<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<String>, D::Error> {
    let message = Option::<String>::deserialize(deserializer)?;
    let updated = match message.as_deref() {
        Some(
            "The executor disconnected. Review this run before continuing; actions were not replayed.",
        ) => "Mira disconnected before the run finished.",
        Some("An action outcome needs review before continuing.") => {
            "One or more actions have an unknown outcome."
        }
        Some(
            "The reply could not be verified. Review this run before continuing; actions were not replayed.",
        ) => "Mira could not confirm the final reply.",
        Some("The tool receipt was not completed. Review before continuing.") => {
            "Mira could not confirm the outcome of this action."
        }
        _ => return Ok(message),
    };
    Ok(Some(updated.to_owned()))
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
    #[serde(default, deserialize_with = "outcome_message")]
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
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Run {
    pub id: Uuid,
    manual: bool,
    workspace_request: Option<Workspace>,
    model: Option<String>,
    effort: Option<String>,
    service_tier: Option<String>,
    settings_resolved: bool,
    conversation_id: Uuid,
    automation_id: Option<Uuid>,
    task_id: Option<Uuid>,
    /// The name of the agent the run answers as. None for Mira.
    agent: Option<String>,
    activity: Option<RunActivity>,
    state: RunState,
    cancel_requested: bool,
    #[serde(default, deserialize_with = "outcome_message")]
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
#[serde(deny_unknown_fields)]
pub(super) struct Context {
    /// Tokens the conversation held in the last model request.
    tokens: i64,
    /// The model's context window in tokens, when the runtime reports one.
    window: Option<i64>,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Counted {
    pub count: i64,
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
