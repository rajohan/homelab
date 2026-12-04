mod read;
mod schema;
mod write;

use crate::Error;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

pub use schema::schema;
pub(crate) use write::prepare_source;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Revision {
    id: Uuid,
    version: i32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ProgressPage {
    id: Uuid,
    before: Option<Uuid>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct NewProgress {
    task_id: Uuid,
    text: String,
}

/// Run a task operation for an authenticated owner. External callers have narrower write access.
pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "tasks.list" => read::list(pool, owner, serde_json::from_value(input)?).await,
        "tasks.read" => read::read(pool, owner, serde_json::from_value(input)?).await,
        "tasks.references" => {
            read::references(pool, owner, serde_json::from_value(input)?).await
        }
        "tasks.create" | "tasks.update" | "tasks.addProgress" => {
            let mut tx = pool.begin().await?;
            let result = write_in(&mut tx, owner, op, input).await?;
            tx.commit().await?;
            Ok(result)
        }
        "tasks.delete" => {
            write::delete(pool, owner, serde_json::from_value(input)?).await
        }
        "tasks.progress" => {
            read::progress(pool, owner, serde_json::from_value(input)?).await
        }
        _ => Err(Error::missing("Unknown task operation.")),
    }
}

pub(crate) async fn write_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "tasks.create" | "tasks.update" => {
            write::save_in(
                tx,
                owner,
                serde_json::from_value(input)?,
                op == "tasks.update",
                None,
            )
            .await
        }
        "tasks.addProgress" => {
            write::add_progress(tx, owner, serde_json::from_value(input)?).await
        }
        _ => Err(Error::missing("Unknown task change.")),
    }
}

fn bounded_text(value: &str, min: usize, max: usize) -> Result<&str, Error> {
    let trimmed = value.trim();
    if !(min..=max).contains(&trimmed.encode_utf16().count()) {
        return Err(Error::bad("A task field is outside its permitted length."));
    }
    Ok(trimmed)
}

const STATUSES: [&str; 4] = ["todo", "in_progress", "blocked", "done"];
const PRIORITIES: [&str; 4] = ["low", "normal", "high", "urgent"];
const ASSIGNEES: [&str; 2] = ["operator", "mira"];
const MAX_REFERENCE: i64 = 9_999_999_999;
