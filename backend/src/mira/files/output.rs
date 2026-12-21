use super::*;
use crate::{attachments::Metadata as File, mcp::serialized_schema};
use serde::Serialize;

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum FileKind {
    Attachment,
    Check,
    Workspace,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Added,
    Deleted,
    Modified,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Edit {
    path: String,
    operation: Operation,
    additions: Option<i32>,
    deletions: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Uuid")]
    patch_id: Option<Uuid>,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Change {
    pub id: Uuid,
    kind: FileKind,
    change: Option<Edit>,
    file: Option<File>,
    pub created_at: String,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Next<'a> {
    pub id: Uuid,
    pub created_at: &'a str,
}

#[derive(Serialize, JsonSchema)]
#[serde(untagged, rename_all_fields = "camelCase", deny_unknown_fields)]
pub(super) enum Attached<'a> {
    Image {
        #[schemars(extend("const" = IMAGE_NOTICE))]
        message: &'a str,
    },
    Recording {
        name: &'a str,
        media_type: &'a str,
        #[schemars(extend("const" = MEDIA_NOTICE))]
        message: &'a str,
    },
    Text {
        name: &'a str,
        text: &'a str,
        next_offset: Option<usize>,
        extraction_truncated: bool,
    },
}
pub(super) const IMAGE_NOTICE: &str = "Images are supplied with their message. Ask the operator to reattach an older image when its pixels are needed.";
pub(super) const CREATED: &str = "Created in this conversation.";
#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Created {
    pub file: File,
    #[schemars(extend("const" = CREATED))]
    pub message: &'static str,
}

pub(in crate::mira) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "mira_files_changes" => {
            serialized_schema::<super::super::output::Page<Change, Next>>()
        }
        "mira_files_list" => serialized_schema::<super::library::Library>(),
        "mira_files_metadata" => serialized_schema::<Vec<File>>(),
        "mira_attachment_read" => serialized_schema::<Attached>(),
        "mira_file_create" => serialized_schema::<Created>(),
        _ => return None,
    })
}
