use super::{commands::File, console, windows};
use crate::mcp::serialized_schema;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Mode {
    View,
    Control,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum GrantState {
    Pending,
    Active,
    Held,
    Stopping,
    Closed,
    Unavailable,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Grant<V> {
    pub id: Uuid,
    pub run_id: Option<Uuid>,
    pub state: GrantState,
    pub mode: Mode,
    pub expires_at: Option<DateTime<Utc>>,
    pub origins: Vec<String>,
    pub initial_url: Option<String>,
    pub verification: V,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ProfileState {
    Active,
    Deleting,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SavedProfile {
    id: Uuid,
    name: String,
    origins: Vec<String>,
    home_network: bool,
    state: ProfileState,
    #[schemars(with = "DateTime<Utc>")]
    created_at: String,
    busy: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(
    tag = "status",
    rename_all = "lowercase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum CommandStatus {
    Accepted,
    Verify { challenge_id: Uuid },
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Placement {
    Server,
    Windows,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct SharedAttachment {
    pub id: Uuid,
    pub name: String,
    pub media_type: String,
    pub bytes: i32,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Download {
    pub attachment: SharedAttachment,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Location<'a> {
    pub url: &'a str,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(tag = "effect", rename_all = "lowercase", deny_unknown_fields)]
pub(crate) enum InputOutcome {
    Unverified,
    /// The operator changed the page after it was observed. Nothing was done.
    Stale,
}

/// Raw domain results, before MCP wraps the value in its structured response.
pub(crate) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "browser_open" | "browser_request" => serialized_schema::<Grant<()>>(),
        "browser_list" => serialized_schema::<Vec<Grant<Option<Uuid>>>>(),
        "browser_stop"
        | "browser_deleteProfile"
        | "browser_downloadPermission"
        | "browser_transfer" => serialized_schema::<()>(),
        "browser_profiles" => serialized_schema::<Vec<SavedProfile>>(),
        "browser_uploads" => serialized_schema::<Vec<File>>(),
        "browser_attach" => serialized_schema::<File>(),
        "browser_verification" => serialized_schema::<Option<windows::Verification>>(),
        "browser_resolveVerification" => serialized_schema::<bool>(),
        "browser_command" => serialized_schema::<CommandStatus>(),
        "browser_console" => serialized_schema::<console::Console>(),
        "mira_browser_wait" => serialized_schema::<super::readiness::Status>(),
        "mira_browser_observe" | "mira_browser_tabs" => super::observation::schema(),
        "mira_browser_download" => serialized_schema::<Download>(),
        "mira_browser_navigate" => serialized_schema::<Location>(),
        "mira_browser_input" => serialized_schema::<InputOutcome>(),
        _ => return None,
    })
}
