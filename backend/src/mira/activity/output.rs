use crate::mcp::serialized_schema;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Event,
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
    /// The run that recorded the entry, where its command output is read.
    run_id: Uuid,
    kind: Kind,
    tool: String,
    state: String,
    /// Status of the submitted job, independent of tool submission.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::mira::follow::JobStatus")]
    job_status: Option<crate::mira::follow::JobStatus>,
    message: Option<String>,
    agent: Option<String>,
    created_at: String,
    finished_at: Option<String>,
    file_path: Option<String>,
    command: Option<Command>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "super::super::proposals::MaintenanceReceipt")]
    maintenance_receipt: Option<super::super::proposals::MaintenanceReceipt>,
    /// The code execution produced by this receipt, if still accessible.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Uuid")]
    code_job_id: Option<Uuid>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Timeline {
    total: i32,
    working: bool,
    next_cursor: Option<Uuid>,
    rows: Vec<Entry>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Source {
    title: String,
    url: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Streams {
    /// Only explicitly returned public web sources, without URL parameters.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Vec<Source>")]
    sources: Option<Vec<Source>>,
    stdout: Option<String>,
    stderr: Option<String>,
    log: Option<String>,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_activity_list" => serialized_schema::<Timeline>(),
        "mira_activity_output" => serialized_schema::<Streams>(),
        _ => return None,
    })
}
