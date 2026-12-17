use crate::Error;
use chrono::{DateTime, Duration, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::PgPool;
use uuid::Uuid;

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

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Before {
    at: DateTime<Utc>,
    id: Uuid,
    kind: String,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Changes {
    since: DateTime<Utc>,
    before: Option<Before>,
    filter: ChangeFilter,
    search: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum ChangeFilter {
    All,
    Jobs,
    Agents,
    Settings,
    Automated,
    Incidents,
    Issues,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Change {
    at: DateTime<Utc>,
    id: Uuid,
    kind: String,
    title: String,
    reason: String,
    actor: String,
    outcome: String,
    automatic: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Timeline {
    since: DateTime<Utc>,
    as_of: DateTime<Utc>,
    changes: Vec<Change>,
    next: Option<Before>,
}

pub(super) async fn changes(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Changes {
        since,
        before,
        filter,
        search,
        limit,
    } = serde_json::from_value(input)?;
    let limit = limit.unwrap_or(40);
    let term = search.as_deref().unwrap_or("").trim();
    if !(1..=60).contains(&limit)
        || term.chars().count() > 120
        || term.chars().any(char::is_control)
    {
        return Err(Error::bad("Invalid changes filter."));
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout='2500ms'")
        .execute(&mut *tx)
        .await?;
    let now = sqlx::query_scalar::<_, DateTime<Utc>>("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let since = since.max(now - Duration::days(31)).min(now);
    let before = before.unwrap_or_else(|| Before {
        at: now,
        id: Uuid::max(),
        kind: String::new(),
    });
    if before.kind.len() > 20 {
        return Err(Error::bad("Invalid timeline position."));
    }
    let mut changes: Vec<_> = sqlx::query_scalar::<_, sqlx::types::Json<Change>>(
        include_str!("workspace_changes.sql"),
    )
    .bind(owner)
    .bind(since)
    .bind(before.at.min(now))
    .bind(before.id)
    .bind(before.kind)
    .bind(json!(filter).as_str().unwrap_or_default())
    .bind(term)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|c| c.0)
    .collect();
    tx.commit().await?;
    let next = if changes.len() > limit as usize {
        changes.pop();
        changes.last().map(|c| Before {
            at: c.at,
            id: c.id,
            kind: c.kind.clone(),
        })
    } else {
        None
    };
    Ok(json!(Timeline {
        since,
        as_of: now,
        changes,
        next
    }))
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Earlier {
    id: Uuid,
    at: DateTime<Utc>,
    outcome: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Reference {
    id: Uuid,
    at: DateTime<Utc>,
    title: String,
    outcome: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct LinkedTask {
    number: i32,
    at: DateTime<Utc>,
    title: String,
    outcome: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct History {
    earlier: Vec<Earlier>,
    #[serde(default)]
    maintenance: Vec<crate::calendar::maintenance::Window>,
    tasks: Vec<LinkedTask>,
    agents: Vec<Reference>,
    jobs: Vec<Reference>,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Repeat {
    id: Uuid,
    name: String,
    host: Option<String>,
    service: Option<String>,
    state: String,
    latest: DateTime<Utc>,
    first: DateTime<Utc>,
    occurrences: i64,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Occurrence {
    id: Uuid,
}

pub(super) async fn history(
    pool: &PgPool,
    owner: &str,
    input: Value,
) -> Result<Value, Error> {
    let Occurrence { id } = serde_json::from_value(input)?;
    let mut data = sqlx::query_scalar::<_, sqlx::types::Json<History>>(include_str!(
        "workspace_incident.sql"
    ))
    .bind(owner)
    .bind(id)
    .fetch_optional(pool)
    .await?
    .ok_or_else(|| Error::missing("This occurrence is no longer available."))?;
    if !crate::is_external() {
        data.0.maintenance =
            crate::calendar::maintenance::context(pool, owner, id).await?;
    }
    Ok(json!(data.0))
}

pub(super) async fn recurring(pool: &PgPool, input: Value) -> Result<Value, Error> {
    super::empty(&input)?;
    let data = sqlx::query_scalar::<_, sqlx::types::Json<Repeat>>(include_str!(
        "workspace_recurring.sql"
    ))
    .fetch_all(pool)
    .await?;
    Ok(json!(data))
}
