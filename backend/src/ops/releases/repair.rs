use super::{
    admission::Confirmation,
    config::{Deployment, Recipe},
    *,
};
use crate::ops::{
    registry::{self, Definition},
    runtime::claims::Claim,
};
use serde::Serialize;
use std::time::Duration;

pub(super) fn definition(
    cfg: &Deployment,
    t: &Recipe,
) -> Result<(Definition, String), Error> {
    // Field order is part of the job fingerprint held by existing confirmations.
    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    struct Spec {
        key: String,
        label: &'static str,
        description: &'static str,
        admission: &'static str,
        capability: &'static str,
        resource_class: &'static str,
        resource_keys: Vec<String>,
        attempt_limit: u8,
        retry_safe: bool,
        timeout_ms: u32,
        interval_seconds: Option<u32>,
    }
    let spec = Spec {
        key: format!("homelab.repair.{}", t.id),
        label: "Stop unresponsive Mira",
        description: "Stop the exact unresponsive executor identified in a reviewed release preparation.",
        admission: "integration",
        capability: "updates:apply",
        resource_class: "interactive",
        resource_keys: cfg.resource_keys(t)?,
        attempt_limit: 1,
        retry_safe: false,
        timeout_ms: 60_000,
        interval_seconds: None,
    };
    let raw = serde_json::to_string(&spec)?;
    Ok((serde_json::from_str(&raw)?, raw))
}
fn changed() -> Error {
    Error::conflict("Prepare the release again. Mira recovered, or work is still active.")
}
async fn confirmed(
    db: &mut sqlx::PgConnection,
    cfg: &Deployment,
    t: &Recipe,
    revision: &str,
) -> Result<Value, Error> {
    let p = plans::prepared(db, t, &t.revision(&cfg.connections)?).await?;
    let plan = p
        .plan
        .filter(|_| p.revision.as_deref() == Some(revision))
        .ok_or_else(changed)?;
    if plans::repair(db, t, Some(&plan)).await?["canStop"] != true {
        return Err(changed());
    }
    Ok(plan)
}

pub(super) async fn request(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let req = Confirmation::parse(input)?;
    let cfg = Deployment::load()?;
    let target = cfg.target(&req.target)?;
    if target.executor().is_none() || inventory::repository()?.is_none() {
        return Err(Error::missing("Mira recovery is not configured."));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let key = format!("{actor}:deployment-repair:{}", req.request_id);
    let action = format!("homelab.repair.{}", target.id);
    let prior: Option<(Uuid, String, Option<String>)> = sqlx::query_as(
        "SELECT id,action,payload->>'revision' FROM job_runs WHERE idempotency_key=$1",
    )
    .bind(&key)
    .fetch_optional(&mut *tx)
    .await?;
    if let Some((id, prior_action, revision)) = prior {
        if prior_action != action || revision.as_deref() != Some(&req.revision) {
            return Err(Error::conflict(
                "This recovery request belongs to another release preparation.",
            ));
        }
        tx.commit().await?;
        return Ok(crate::ops::responses::id(id));
    }
    let (def, raw) = registry::definition(&mut tx, &action).await?;
    if raw != definition(&cfg, target)?.1 {
        return Err(Error::conflict(
            "Refresh the worker's release configuration.",
        ));
    }
    let plan = confirmed(&mut tx, &cfg, target, &req.revision).await?;
    if !req.matches(&plan) {
        return Err(changed());
    }
    let id = registry::enqueue_integration(
        &mut tx,
        &def,
        &raw,
        actor,
        &key,
        &json!({"revision":req.revision}),
        &def.label,
    )
    .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}
pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Input {
        revision: String,
    }
    let input: Input = serde_json::from_value(claim.payload.clone())?;
    let cfg = Deployment::load()?;
    let t = cfg.target(
        claim
            .action
            .strip_prefix("homelab.repair.")
            .ok_or_else(changed)?,
    )?;
    let executor = t.executor().ok_or_else(changed)?;
    claim
        .progress(pool, "Checking the reviewed executor and in-flight work.")
        .await?;
    // Publish before taking the writer fence, which must stay held across SSH.
    // The authoritative confirmation is repeated under that fence below.
    let mut tx = claim.transaction(pool).await?;
    confirmed(&mut tx, &cfg, t, &input.revision).await?;
    let impact = crate::calendar::automatic::Interruption::services(
        "Stop unresponsive Mira".into(),
        &cfg.connection(t)?.source,
        [executor],
        60,
    );
    crate::calendar::automatic::Work::Job(claim.id)
        .start(&mut tx, impact)
        .await?;
    tx.commit().await?;
    let mut tx = claim.queue_transaction(pool).await?;
    // A lost heartbeat alone does not prove that the old executor stopped dispatching.
    // Fence all writers until the scoped host call returns, or leave a busy service alone.
    sqlx::query("LOCK TABLE mira_runtime_status,mira_runs,mira_chat_inputs,mira_code_jobs,mira_integration_state,
        mira_mail_drafts,mira_code_publications,mira_improvements,
        mira_computer_commands,mira_browser_processes IN SHARE MODE NOWAIT").execute(&mut *tx).await?;
    let p = confirmed(&mut tx, &cfg, t, &input.revision).await?;
    let expected = &p["expected"];
    let receipt = host::call(
        cfg.connection(t)?,
        "release-stop-mira",
        &json!({"targetHash":evidence::digest(&json!(t)),
        "expected":expected,"deadline":chrono::Utc::now().timestamp()+30}),
        Duration::from_secs(30),
    )
    .await?;
    if receipt["stopped"] != true
        || receipt["id"] != expected["containers"][executor]["id"]
    {
        return Err(changed());
    }
    sqlx::query("DELETE FROM operation_snapshots WHERE key=$1")
        .bind(format!("homelab.prepare.{}", t.id))
        .execute(&mut *tx)
        .await?;
    crate::events::append(&mut tx, "system:operations", "releases.prepared", &t.id)
        .await?;
    tx.commit().await?;
    claim
        .progress(
            pool,
            "Mira stopped. Prepare the release again to verify the new host state.",
        )
        .await
}
