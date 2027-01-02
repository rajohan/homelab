use super::*;
use crate::{mcp::serialized_schema, mira::conversations::output::Role};
use serde::Serialize;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ReplyState {
    Streaming,
    Completed,
    Interrupted,
    Failed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Excerpt {
    pub(in crate::mira) message_id: Uuid,
    source_message_id: Uuid,
    part_id: Uuid,
    role: Role,
    /// The specialist or helper that wrote it. Without one, a user message is the
    /// operator's and an assistant message is Mira's; a user message from `Mira` is one
    /// Mira wrote to an agent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    state: ReplyState,
    created_at: String,
    pub(in crate::mira) truncated: bool,
    pub(in crate::mira) excerpt: String,
    pub(in crate::mira) attachment_ids: Vec<Uuid>,
    /// Who reacted to it with which emoji: the operator, Mira or an agent by name.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    reactions: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct BrowsePage {
    pub conversation_id: Uuid,
    pub source: String,
    #[schemars(length(max = 8))]
    pub rows: Vec<Excerpt>,
    pub next_before_message_id: Option<Uuid>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Source {
    conversation_id: Uuid,
    title: String,
    message_id: Uuid,
    role: Role,
    /// The specialist or helper that wrote it, as on conversation excerpts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    created_at: String,
    source: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Hit {
    #[serde(flatten)]
    source: Source,
    excerpt: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct SearchPage {
    #[schemars(length(max = 8))]
    pub rows: Vec<Hit>,
    pub more_available: bool,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Chunk {
    #[serde(flatten)]
    source: Source,
    state: ReplyState,
    content: String,
    next_offset: Option<i32>,
}

impl Chunk {
    pub(super) fn position(&self) -> (Uuid, Uuid) {
        (self.source.conversation_id, self.source.message_id)
    }
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Neighbor {
    message_id: Uuid,
    role: Role,
    /// The specialist or helper that wrote it, as on conversation excerpts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    author: Option<String>,
    state: ReplyState,
    created_at: String,
    excerpt: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Detail {
    #[serde(flatten)]
    pub message: Chunk,
    #[schemars(length(max = 4))]
    pub context: Vec<Neighbor>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Title {
    pub id: Uuid,
    title: String,
    version: i32,
    updated_at: String,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_work_results" => serialized_schema::<work::Page>(),
        "mira_conversation_history" => serialized_schema::<BrowsePage>(),
        "mira_history_search" => serialized_schema::<SearchPage>(),
        "mira_history_titles" => serialized_schema::<crate::mira::output::Page<Title>>(),
        "mira_history_read" => serialized_schema::<Detail>(),
        _ => return None,
    })
}
