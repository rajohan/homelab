use super::{commands, operator::Mode};
use crate::mcp::serialized_schema;
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{Row, postgres::PgRow};
use uuid::Uuid;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ComputerState {
    Paired,
    Pending,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Platform {
    Win32,
    Linux,
    Darwin,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Computer {
    id: Uuid,
    label: String,
    version: i32,
    state: ComputerState,
    platform: Option<Platform>,
    companion_version: Option<String>,
    paired_at: Option<DateTime<Utc>>,
    expires_at: DateTime<Utc>,
    last_seen_at: Option<DateTime<Utc>>,
    connected: bool,
    sharing_compatible: bool,
    chat_control: bool,
}

impl Computer {
    pub(super) fn from_row(row: &PgRow) -> Result<Self, crate::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            label: row.try_get("label")?,
            version: row.try_get("version")?,
            state: serde_json::from_value(json!(row.try_get::<&str, _>("state")?))?,
            platform: serde_json::from_value(json!(
                row.try_get::<Option<&str>, _>("platform")?
            ))?,
            companion_version: row.try_get("companion_version")?,
            paired_at: row.try_get("paired_at")?,
            expires_at: row.try_get("expires_at")?,
            last_seen_at: row.try_get("last_seen_at")?,
            connected: row.try_get("connected")?,
            sharing_compatible: super::sharing_compatible(row)?,
            chat_control: row.try_get("chat_control")?,
        })
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Pairing {
    pub id: Uuid,
    pub token: String,
    pub version: i32,
    pub expires_at: DateTime<Utc>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum GrantState {
    Active,
    Pending,
    Expired,
    Stopped,
    Unavailable,
}

/// A window is the implicit scope and its key is omitted from responses.
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum SharedScope {
    Desktop,
    Displays,
}
impl SharedScope {
    pub fn from_row(scope: &str) -> Result<Option<Self>, crate::Error> {
        match scope {
            "window" => Ok(None),
            "desktop" => Ok(Some(Self::Desktop)),
            "displays" => Ok(Some(Self::Displays)),
            _ => Err(crate::Error::precondition("Unknown computer access scope.")),
        }
    }
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Access {
    pub id: Uuid,
    pub computer_id: Uuid,
    pub run_id: Uuid,
    pub state: GrantState,
    pub mode: Mode,
    #[schemars(with = "DateTime<Utc>")]
    pub expires_at: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("const" = true))]
    pub keep_open: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    #[schemars(extend("const" = true))]
    pub automatic: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "SharedScope")]
    pub scope: Option<SharedScope>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct Installer {
    version: String,
    revision: String,
    size: u64,
    sha256: String,
    url: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Download {
    pub download: Option<Installer>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "camelCase", deny_unknown_fields)]
pub(super) enum Status {
    Ready {
        mode: Mode,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[schemars(with = "SharedScope")]
        scope: Option<SharedScope>,
    },
    Pending,
    Stopped,
    Offline,
    Waiting,
    ChooseComputer,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "state", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Finish {
    FinishingAfterReply,
}

/// Raw results of operator and run-scoped computer tools.
pub(crate) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "computers_access_list" => serialized_schema::<Vec<Access>>(),
        "computers_access_request" => serialized_schema::<Access>(),
        "computers_access_stop" | "computers_revoke" => serialized_schema::<()>(),
        "computers_editor" => serialized_schema::<Option<super::editor::Status>>(),
        "computers_editor_sync" => serialized_schema::<Option<Uuid>>(),
        "computers_list" => serialized_schema::<Vec<Computer>>(),
        "computers_pair" => serialized_schema::<Pairing>(),
        "computers_download" => serialized_schema::<Download>(),
        "mira_computer_wait" => serialized_schema::<Status>(),
        "mira_computer_observe" => commands::observation_schema(),
        "mira_computer_input" => crate::mcp::input_schema::<commands::CompletedEffect>(),
        "mira_live_assistance_finish" => serialized_schema::<Finish>(),
        _ => return None,
    })
}
