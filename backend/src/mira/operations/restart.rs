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
    proposals::reserve(&mut tx, who).await?;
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
    proposals::publish(
        tx,
        who,
        receipt,
        PROPOSE,
        &reviewed,
        "Waiting for the operator to confirm this service restart.",
    )
    .await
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
