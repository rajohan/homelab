//! Serialized log results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Page {
    pub(in crate::ops) entries: Vec<crate::ops::logs::Entry>,
    pub(in crate::ops) next_cursor: Option<crate::ops::logs::Cursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Sources {
    pub(in crate::ops) configured: bool,
    pub(in crate::ops) sources: Vec<crate::ops::logs::Source>,
}
