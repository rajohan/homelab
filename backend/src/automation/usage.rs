//! A single bounded receipt per token. Neither arguments nor response bodies
//! belong here, including when the rejected input was attacker-controlled.
use crate::{Error, access::Machine};
use axum::http::StatusCode;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sqlx::PgPool;
use uuid::Uuid;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Action {
    operation: String,
    at: String,
    result: Outcome,
    job: Option<Uuid>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
enum Outcome {
    Completed,
    MissingPermission,
    Restricted,
    Failed,
}

pub(crate) async fn record(
    pool: &PgPool,
    machine: &Machine,
    operation: &str,
    granted: bool,
    result: &Result<Value, Error>,
) {
    if operation == "automation_access" {
        return;
    }
    let outcome = match result {
        Ok(_) => Outcome::Completed,
        Err(_) if !granted => Outcome::MissingPermission,
        Err(Error(StatusCode::FORBIDDEN, _)) => Outcome::Restricted,
        Err(_) => Outcome::Failed,
    };
    let job = match (operation, result) {
        (
            "ops_applications_request"
            | "ops_jobs_run"
            | "ops_updates_check"
            | "ops_updates_prepare"
            | "ops_updates_request",
            Ok(value),
        ) => value["id"].as_str().and_then(|id| id.parse().ok()),
        _ => None,
    };
    let action = Action {
        operation: operation.replace('.', "_"),
        at: chrono::Utc::now().to_rfc3339(),
        result: outcome,
        job,
    };
    // A failed telemetry write must never turn a successful action into a retry.
    if sqlx::query(
        "UPDATE automation_credentials SET last_action=$1
        WHERE account_id=$2 AND id=$3 AND (last_action IS NULL OR
          (last_action->>'at')::timestamptz <= ($1->>'at')::timestamptz)",
    )
    .bind(sqlx::types::Json(action))
    .bind(machine.id)
    .bind(machine.credential)
    .execute(pool)
    .await
    .is_err()
    {
        tracing::warn!("Could not record API action metadata");
    }
}
