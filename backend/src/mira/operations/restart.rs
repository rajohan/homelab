//! A proposal refers to an existing service plan. Only the verified operator queues it.
use super::*;
use crate::mira::{proposals, turns};
use sqlx::{Postgres, Transaction};

pub(in crate::mira) const PROPOSE: &str = "mira_service_restart_propose";

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    #[schemars(regex(pattern = "^[a-z][a-z0-9-]{0,63}$"))]
    target: String,
    #[schemars(regex(pattern = "^[a-f0-9]{64}$"))]
    revision: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(
    tag = "state",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(super) enum Awaiting {
    AwaitingApproval { request_id: Uuid },
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Reviewed {
    target: String,
    revision: String,
    label: String,
    host: String,
    unit: Option<String>,
    impact: String,
    permission_epoch: Option<String>,
}

impl Reviewed {
    fn from_receipt(value: &Value, hash: &str) -> Result<Self, Error> {
        let reviewed: Self = serde_json::from_value(value.clone())?;
        if !name(&reviewed.target, false)
            || !proposals::valid_hash(&reviewed.revision)
            || serde_json::to_value(&reviewed)? != *value
            || turns::fingerprint(&reviewed)? != hash
        {
            return Err(Error::conflict(
                "The service plan differs from the reviewed request.",
            ));
        }
        Ok(reviewed)
    }
}
pub(in crate::mira) fn valid_restart(value: &Value, hash: &str) -> bool {
    Reviewed::from_receipt(value, hash).is_ok()
}

pub(super) async fn propose(
    pool: &PgPool,
    who: &RunPrincipal,
    receipt: Uuid,
    input: Value,
    bound: Option<String>,
) -> Result<Value, Error> {
    let request: Request = serde_json::from_value(input)?;
    if !name(&request.target, false) || !proposals::valid_hash(&request.revision) {
        return Err(Error::bad(
            "Select a service and its current plan revision.",
        ));
    }
    let plans =
        crate::mira::dashboard::call(pool, who, "ops_maintenance_plans", json!({}))
            .await?;
    let plan = plans
        .as_array()
        .and_then(|rows| {
            rows.iter().find(|plan| {
                plan["target"] == request.target
                    && plan["revision"] == request.revision
                    && plan["kind"] == "service"
                    && plan["allowed"] == true
            })
        })
        .ok_or_else(|| Error::conflict(
            "This service restart is unavailable or has changed. Read the current plans."
        ))?;
    let reviewed = Reviewed {
        target: request.target,
        revision: request.revision,
        label: serde_json::from_value(plan["label"].clone())?,
        host: serde_json::from_value(plan["host"]["label"].clone())?,
        unit: serde_json::from_value(plan["unit"].clone())?,
        impact: serde_json::from_value(plan["impact"].clone())?,
        permission_epoch: bound,
    };
    if !who.refresh_for(pool, PROPOSE).await?.allows(PROPOSE) {
        return Err(unavailable());
    }
    let mut tx = pool.begin().await?;
    proposals::lock_owner(&mut tx, who.owner()).await?;
    let count = sqlx::query_scalar::<_, i64>("SELECT count(*) FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
      WHERE r.owner=$1 AND r.conversation_id=$2 AND t.state='awaiting_approval' AND t.created_at>now()-interval '24 hours'")
        .bind(who.owner())
        .bind(who.chat())
        .fetch_one(&mut *tx)
        .await?;
    if count >= 20 {
        return Err(Error::precondition(
            "Review an existing request before proposing another.",
        ));
    }
    let observed = plan["capturedAt"].as_str().ok_or_else(|| {
        Error::conflict("Refresh the service status before proposing this restart.")
    })?;
    let prior = sqlx::query_scalar::<_, Uuid>(include_str!("restart_blocker.sql"))
        .bind(who.owner())
        .bind(who.chat())
        .bind(PROPOSE)
        .bind(turns::fingerprint(&reviewed)?)
        .bind(who.id())
        .bind(observed)
        .fetch_optional(&mut *tx)
        .await?;
    if let Some(id) = prior {
        return Err(Error::conflict(&format!(
            "This exact service restart already has a decision or pending request ({id})."
        )));
    }
    let saved = sqlx::query("UPDATE mira_tool_receipts t SET state='awaiting_approval',proposal=$6,input_hash=$7,
        message='Waiting for the operator to confirm this service restart.',finished_at=clock_timestamp()
        WHERE t.id=$1 AND t.run_id=$2 AND t.tool=$4 AND t.state='running' AND EXISTS(SELECT FROM mira_runs r
        WHERE r.id=t.run_id AND r.owner=$8 AND r.conversation_id=$9 AND r.manual AND r.automation_id IS NULL AND r.state='running'
        AND r.lease_token=$3 AND r.lease_expires_at>clock_timestamp() AND NOT r.cancel_requested
        AND r.approval_revoked_at::text IS NOT DISTINCT FROM $5 AND NOT EXISTS(SELECT FROM mira_tasks task WHERE task.id=r.task_id
        AND task.owner=r.owner AND (task.deleted_at IS NOT NULL OR task.work_stopped_at>=r.created_at)) FOR UPDATE)")
        .bind(receipt)
        .bind(who.id())
        .bind(who.lease())
        .bind(PROPOSE)
        .bind(reviewed.permission_epoch.as_deref())
        .bind(json!(reviewed))
        .bind(turns::fingerprint(&reviewed)?)
        .bind(who.owner())
        .bind(who.chat())
        .execute(&mut *tx)
        .await?;
    if saved.rows_affected() != 1 {
        return Err(unavailable());
    }
    crate::events::append(
        &mut tx,
        who.owner(),
        "conversation.proposal_requested",
        &who.chat().to_string(),
    )
    .await?;
    crate::events::append(
        &mut tx,
        who.owner(),
        "attention.approval",
        &who.chat().to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(json!(Awaiting::AwaitingApproval {
        request_id: receipt
    }))
}

pub(in crate::mira) async fn queue_restart(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    request: Uuid,
    payload: &Value,
    hash: &str,
) -> Result<(Uuid, bool), Error> {
    let reviewed = Reviewed::from_receipt(payload, hash)?;
    crate::ops::maintenance::reviewed_service(
        tx,
        &crate::actor(owner),
        request,
        reviewed.target,
        reviewed.revision,
    )
    .await
}
