//! Operational tools use the operator's Dashboard profile or linked account.
//! Reports use a read-only subset.
use crate::{Error, access::Machine, ops};
use serde_json::Value;
mod permit;
pub(super) mod profile;
pub(crate) use permit::Ticket;

/// Report readers share one rule across delegation, provider hints and receipts.
pub(super) fn report(op: &str) -> bool {
    ops::grant(op).is_some() && ops::read_only(op)
}
pub(super) fn read(op: &str) -> bool {
    matches!(op, "system_weather" | "system_status") || report(op)
}
pub(crate) fn operation(op: &str) -> bool {
    matches!(op, "system_weather" | "system_status") || ops::grant(op).is_some()
}
pub(super) fn allows(machine: &Machine, op: &str, manual: bool) -> bool {
    if !machine.allows(op) {
        return false;
    }
    if read(op) {
        return true;
    }
    manual
        && match op {
            "ops_applications_request"
            | "ops_notifications_publish"
            | "ops_jobs_cancel"
            | "ops_schedules_setEnabled"
            | "ops_schedules_update"
            | "ops_worker_setPaused"
            | "ops_updates_check"
            | "ops_updates_request"
            | "ops_updates_batchRequest" => true,
            "ops_updates_prepare" => {
                machine.is_mira_profile() && machine.has_grant("mira:jobs:submit")
            }
            "ops_jobs_run" => {
                [
                    "infrastructure:refresh",
                    "alerts:refresh",
                    "backups:refresh",
                    "operations:maintain",
                ]
                .iter()
                .any(|g| machine.has_grant(g))
                    || (machine.is_mira_profile()
                        && machine.has_grant("mira:jobs:submit"))
            }
            _ => false,
        }
}

/// Ordinary jobs still check their live definition, action grant and payload
/// at admission. Only the direct lead can use the expanded set.
pub(crate) fn check_input(
    run: &super::authority::RunPrincipal,
    op: &str,
    input: &Value,
) -> Result<(), Error> {
    if matches!(op, "ops_jobs_run" | "ops_updates_prepare")
        && run.direct_chat()
        && run.partner().is_none()
        && run.connection().is_ok_and(|account| {
            account.is_mira_profile() && account.has_grant("mira:jobs:submit")
        })
    {
        return Ok(());
    }
    if op == "ops_updates_prepare" {
        return Err(Error::forbidden(
            "Update preparation requires a direct chat.",
        ));
    }
    if op == "ops_jobs_run"
        && (!matches!(
            input["action"].as_str(),
            Some(
                "infrastructure.metrics"
                    | "monitoring.alerts"
                    | "backups.status"
                    | "system.retention"
            )
        ) || input
            .get("payload")
            .is_some_and(|v| v.as_object().is_none_or(|o| !o.is_empty())))
    {
        return Err(Error::forbidden(
            "Choose a supported collection or retention job. Other operations use their dedicated controls.",
        ));
    }
    Ok(())
}

fn failure(err: homelab_mcp_client::Failure) -> Error {
    use homelab_mcp_client::Failure;
    match err {
        Failure::Rejected { status, message } => Error(
            axum::http::StatusCode::from_u16(status)
                .unwrap_or(axum::http::StatusCode::BAD_GATEWAY),
            message,
        ),
        err => Error::precondition(&err.to_string()),
    }
}
pub(crate) async fn call(
    pool: &sqlx::PgPool,
    run: &super::authority::RunPrincipal,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    check_input(run, op, &input)?;
    let endpoint = run.endpoint()?;
    let decision = super::review::before(pool, run, op, &input).await?;
    let current = run.refresh_for(pool, op).await?;
    let ticket = permit::issue(pool, &current, op, &input, decision).await?;
    let client = endpoint.bind(ticket).map_err(failure)?;
    client.connect().await.map_err(failure)?;
    match client.call(op, input).await {
        Ok(value) => Ok(value),
        Err(err) => {
            let uncertain = matches!(
                &err,
                homelab_mcp_client::Failure::Unconfirmed
                    | homelab_mcp_client::Failure::Rejected {
                        status: 500..=599,
                        ..
                    }
            );
            if uncertain
                && !read(op)
                && let Ok(receipt) = super::RECEIPT.try_with(|id| *id)
            {
                sqlx::query("UPDATE mira_tool_receipts SET state='unknown',message='The dashboard did not confirm this action. Inspect its result before retrying.',finished_at=clock_timestamp() WHERE id=$1 AND run_id=$2 AND state='running'")
                    .bind(receipt).bind(run.id()).execute(pool).await?;
            }
            Err(failure(err))
        }
    }
}

pub(super) async fn capture(
    pool: &sqlx::PgPool,
    run: &super::authority::RunPrincipal,
    source: &str,
) -> Result<(uuid::Uuid, Option<chrono::DateTime<chrono::Utc>>), Error> {
    #[derive(serde::Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Capture {
        publisher: uuid::Uuid,
        captured_at: Option<chrono::DateTime<chrono::Utc>>,
    }
    let data = call(
        pool,
        run,
        "ops_updates_sourceCapture",
        serde_json::json!({"source":source}),
    )
    .await?;
    let capture: Capture = serde_json::from_value(data).map_err(|_| {
        Error::precondition("The dashboard returned an invalid inventory capture.")
    })?;
    Ok((capture.publisher, capture.captured_at))
}
