//! Serialized applications results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct LogPage {
    pub(in crate::ops) entries: Vec<crate::ops::applications::logs::Entry>,
    pub(in crate::ops) next_cursor: Option<crate::ops::applications::logs::Cursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Project {
    pub(in crate::ops) host: String,
    pub(in crate::ops) name: String,
    pub(in crate::ops) revision: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Applications {
    pub(in crate::ops) configured: bool,
    pub(in crate::ops) fresh: bool,
    pub(in crate::ops) inventory: Option<crate::ops::applications::Inventory>,
    pub(in crate::ops) log_hosts: Vec<String>,
    pub(in crate::ops) projects: Vec<Project>,
}
