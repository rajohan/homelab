use super::{preview, read};
use crate::Caller;
use base64::{Engine, engine::general_purpose::STANDARD};
use rmcp::{
    ErrorData,
    model::{
        CacheScope, ListResourceTemplatesResult, ReadResourceResult, ResourceContents,
        ResourceTemplate,
    },
};
use sqlx::PgPool;
use uuid::Uuid;

const PREFIX: &str = "homelab://files/";

pub(crate) fn templates(caller: &Caller) -> ListResourceTemplatesResult {
    let mut items = Vec::new();
    if caller.allows("mira_files_metadata") {
        items.push(ResourceTemplate::new("homelab://files/{id}/preview","File text preview")
            .with_description("Read a bounded text, PDF, Office or OpenDocument preview for a file returned by mira_files_list.")
            .with_mime_type("application/json"));
        items.push(ResourceTemplate::new("homelab://files/{id}","Original file")
            .with_description("Retrieve the original attachment bytes for an explicit file request."));
    }
    ListResourceTemplatesResult::with_all_items(items)
        .with_ttl_ms(0)
        .with_cache_scope(CacheScope::Private)
}

/// File contents are fetched only on explicit resource reads. Listing files returns metadata.
pub(crate) async fn resolve(
    pool: &PgPool,
    caller: &Caller,
    uri: &str,
) -> Option<Result<ReadResourceResult, ErrorData>> {
    let rest = uri.strip_prefix(PREFIX)?;
    let (id, text) = rest
        .strip_suffix("/preview")
        .map_or((rest, false), |id| (id, true));
    let missing = || ErrorData::resource_not_found("File not found.", None);
    Some(
        async {
            if !caller.allows("mira_files_metadata") {
                return Err(missing());
            }
            let id = Uuid::parse_str(id)
                .ok()
                .filter(|uuid| uuid.to_string() == id)
                .ok_or_else(missing)?;
            let (metadata, bytes) =
                read(pool, caller.owner(), id).await.map_err(|error| {
                    if error.0 == axum::http::StatusCode::NOT_FOUND {
                        missing()
                    } else {
                        ErrorData::internal_error(error.1, None)
                    }
                })?;
            let content = if text {
                let preview =
                    preview::content(&metadata.name, &metadata.media_type, &bytes)
                        .await
                        .map_err(|e| ErrorData::invalid_params(e.1, None))?;
                ResourceContents::text(
                    serde_json::to_string(&preview)
                        .expect("text preview is serializable"),
                    uri,
                )
                .with_mime_type("application/json")
            } else if metadata.media_type.starts_with("text/") {
                let text = String::from_utf8(bytes).map_err(|_| {
                    ErrorData::internal_error("File encoding is invalid.", None)
                })?;
                ResourceContents::text(text, uri).with_mime_type(metadata.media_type)
            } else {
                ResourceContents::blob(STANDARD.encode(bytes), uri)
                    .with_mime_type(metadata.media_type)
            };
            Ok(ReadResourceResult::new(vec![content])
                .with_ttl_ms(0)
                .with_cache_scope(CacheScope::Private))
        }
        .await,
    )
}
