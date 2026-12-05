use super::super::{conversations::output::Role, output::Page};
use crate::mcp::serialized_schema;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Note,
    Tool,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum CommandKind {
    Tool,
    Search,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Command {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "CommandKind")]
    kind: Option<CommandKind>,
    text: String,
    target: String,
    exit_code: Option<i64>,
    has_output: bool,
    truncated: bool,
    withheld: bool,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    id: String,
    kind: Kind,
    tool: String,
    state: String,
    message: Option<String>,
    created_at: String,
    file_path: Option<String>,
    command: Option<Command>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "super::super::proposals::MaintenanceReceipt")]
    maintenance_receipt: Option<super::super::proposals::MaintenanceReceipt>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Timeline {
    total: i32,
    next_cursor: Option<Uuid>,
    rows: Vec<Entry>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Streams {
    stdout: Option<String>,
    stderr: Option<String>,
    log: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Agent {
    pub id: Uuid,
    name: String,
    state: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Details {
    #[serde(flatten)]
    agent: Agent,
    run_id: Uuid,
    thread_id: Uuid,
    model: Option<String>,
    effort: Option<String>,
    assignment: Option<String>,
    reply: Option<String>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Message {
    pub id: Uuid,
    pub turn: String,
    pub position: i32,
    role: Role,
    content: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Next<'a> {
    pub id: Uuid,
    pub turn: &'a str,
    pub position: i32,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Transcript<'a> {
    #[serde(flatten)]
    pub agent: Details,
    pub messages: Vec<&'a Message>,
    pub next_cursor: Option<Next<'a>>,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_activity_list" => serialized_schema::<Timeline>(),
        "mira_activity_output" => serialized_schema::<Streams>(),
        "mira_activity_subagents" => serialized_schema::<Page<Agent>>(),
        "mira_activity_subagent" => serialized_schema::<Transcript>(),
        _ => return None,
    })
}
