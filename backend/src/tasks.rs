mod model;
mod read;
mod schema;
mod write;

use crate::Error;
use model::Update;
use serde_json::{Value, json};
use sqlx::PgPool;

pub(crate) use schema::output_schema;
pub use schema::schema;
pub(crate) use write::{lock, prepare_source, try_lock};

/// Link an operator's goal to the open chat. Normal task admission enforces
/// one task per conversation and keeps its agent and model choices.
pub(crate) async fn start_goal(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    chat: uuid::Uuid,
    objective: &str,
) -> Result<(), Error> {
    let mut units = 0;
    let title: String = objective
        .chars()
        .take_while(|c| {
            units += c.len_utf16();
            units <= model::MAX_TITLE
        })
        .collect();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let edit = model::Edit {
        title,
        description: objective.to_owned(),
        completion_criteria: "Verify the requested outcome and record the evidence. If blocked, record the decision or action needed.".to_owned(),
        status: model::Status::InProgress,
        assignee: model::Assignee::Mira,
        priority: model::Priority::Normal,
        labels: vec![model::Label("goal".to_owned())],
        due_at: None,
        conversation_id: Some(chat),
        start_settings: None,
        auto_start: None,
        fallback_models: None,
    };
    let saved = write::save_in(tx, owner, edit, None, None).await?;
    crate::event(tx, owner, "task.run_requested", &saved.id.to_string()).await?;
    Ok(())
}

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
        "tasks.create"
        | "tasks.update"
        | "tasks.addProgress"
        | "tasks.changeProgress"
        | "tasks.delete" => {
            let mut tx = pool.begin().await?;
            let result = write_in(&mut tx, owner, op, input).await?;
            tx.commit().await?;
            result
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
            let edit = serde_json::from_value(input)?;
            json!(write::save_in(tx, owner, edit, None, None).await?)
        }
        "tasks.update" => {
            let request: Update = serde_json::from_value(input)?;
            json!(
                write::save_in(tx, owner, request.edit, Some(request.revision), None)
                    .await?
            )
        }
        "tasks.changeProgress" => {
            json!(
                write::change_progress(tx, owner, serde_json::from_value(input)?).await?
            )
        }
        "tasks.addProgress" => {
            json!(write::add_progress(tx, owner, serde_json::from_value(input)?).await?)
        }
        "tasks.delete" => {
            write::delete(tx, owner, serde_json::from_value(input)?).await?;
            Value::Null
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
