//! A bounded index for the operator. Read logs, edits and PR text only on demand.
use super::*;
use crate::mira::output::Page;
use chrono::{DateTime, Utc};

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Cursor {
    created_at: DateTime<Utc>,
    id: Uuid,
    #[schemars(regex(pattern = "^(code|job)$"))]
    kind: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Query {
    before: Option<Cursor>,
}

pub(super) async fn read(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Query { before } = serde_json::from_value(input)?;
    let before = before.as_ref();
    let mut items = sqlx::query_as::<
        _,
        (
            sqlx::types::Json<output::CodeEntry>,
            DateTime<Utc>,
            Uuid,
            String,
        ),
    >(include_str!("history.sql"))
    .bind(owner)
    .bind(before.map(|c| c.created_at))
    .bind(before.map(|c| c.id))
    .bind(before.map(|c| &c.kind))
    .fetch_all(pool)
    .await?;
    let more = items.len() > 20;
    items.truncate(20);
    let next_cursor = items
        .last()
        .filter(|_| more)
        .map(|(_, created_at, id, kind)| Cursor {
            created_at: *created_at,
            id: *id,
            kind: kind.clone(),
        });
    Ok(json!(Page {
        rows: items.into_iter().map(|(entry, ..)| entry.0).collect(),
        next_cursor,
    }))
}
