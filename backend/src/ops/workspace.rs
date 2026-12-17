use crate::Error;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Search {
    term: String,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Match {
    kind: String,
    key: String,
    title: String,
    detail: String,
}

pub(super) fn schema() -> Value {
    super::object(
        json!({"term":{"type":"string","minLength":1,"maxLength":120}}),
        &["term"],
    )
}

// The command menu spans both operator-private and shared resources. Do not
// expose it through the machine catalog, even for accounts with read grants.
pub(super) async fn search(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Search { term } = serde_json::from_value(input)?;
    let term = term.trim();
    if term.is_empty() || term.chars().count() > 120 || term.chars().any(char::is_control)
    {
        return Err(Error::bad("Enter a short search term."));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout = '1500ms'")
        .execute(&mut *tx)
        .await?;
    let matches = sqlx::query_as::<_, (String, String, String, String)>(include_str!(
        "workspace_search.sql"
    ))
    .bind(owner)
    .bind(term)
    .fetch_all(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(json!(
        matches
            .into_iter()
            .map(|(kind, key, title, detail)| Match {
                kind,
                key,
                title,
                detail
            })
            .collect::<Vec<_>>()
    ))
}
