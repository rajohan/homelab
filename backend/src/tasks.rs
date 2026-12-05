mod model;
mod read;
mod schema;
mod write;

use crate::Error;
use model::{Create, Update};
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) use schema::output_schema;
pub use schema::schema;
pub(crate) use write::prepare_source;

/// Run a task operation for an authenticated owner. External callers have narrower write access.
pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    Ok(match op {
        "tasks.list" => {
            json!(read::list(pool, owner, serde_json::from_value(input)?).await?)
        }
        "tasks.read" => {
            json!(read::read(pool, owner, serde_json::from_value(input)?).await?)
        }
        "tasks.references" => {
            json!(read::references(pool, owner, serde_json::from_value(input)?).await?)
        }
        "tasks.create" | "tasks.update" | "tasks.addProgress" => {
            let mut tx = pool.begin().await?;
            let result = write_in(&mut tx, owner, op, input).await?;
            tx.commit().await?;
            result
        }
        "tasks.delete" => {
            write::delete(pool, owner, serde_json::from_value(input)?).await?;
            Value::Null
        }
        "tasks.progress" => {
            json!(read::progress(pool, owner, serde_json::from_value(input)?).await?)
        }
        _ => return Err(Error::missing("Unknown task operation.")),
    })
}

pub(crate) async fn write_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    Ok(match op {
        "tasks.create" => {
            let request: Create = serde_json::from_value(input)?;
            json!(write::save_in(tx, owner, request.edit, None, None).await?)
        }
        "tasks.update" => {
            let request: Update = serde_json::from_value(input)?;
            json!(
                write::save_in(tx, owner, request.edit, Some(request.revision), None)
                    .await?
            )
        }
        "tasks.addProgress" => {
            json!(write::add_progress(tx, owner, serde_json::from_value(input)?).await?)
        }
        _ => return Err(Error::missing("Unknown task change.")),
    })
}

fn bounded_text(value: &str, min: usize, max: usize) -> Result<&str, Error> {
    let trimmed = value.trim();
    if !(min..=max).contains(&trimmed.encode_utf16().count()) {
        return Err(Error::bad("A task field is outside its permitted length."));
    }
    Ok(trimmed)
}
