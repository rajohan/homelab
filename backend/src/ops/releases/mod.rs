mod admission;
pub(in crate::ops) mod automatic;
mod config;
pub(crate) mod coordinator;
mod evidence;
pub(crate) mod inventory;
mod observations;
pub(in crate::ops) mod plans;
mod policy;
pub(in crate::ops) mod preparation;
pub(in crate::ops) mod published;
mod reconcile;
pub(in crate::ops) mod repair;
pub(in crate::ops) mod tools;
mod transport;

use super::*;
use homelab_versions::{product, release_image_version};
use serde::Deserialize;

/// Export the local recipes for one SSH connection at provisioning time.
pub(crate) fn host_authorities(connection: &str) -> Result<Value, Error> {
    let cfg = config::Deployment::load()?;
    let repo = inventory::repository()?
        .ok_or_else(|| Error::precondition("Set the release repository."))?;
    let mut entries = Vec::new();
    for target in &cfg.targets {
        for host in target
            .auth
            .as_deref()
            .into_iter()
            .chain([target])
            .filter(|h| h.connection == connection)
        {
            let entry = json!({"repository":repo,"target":host});
            if !entries.contains(&entry) {
                entries.push(entry);
            }
        }
    }
    if entries.is_empty() {
        return Err(Error::missing("No release recipe uses this connection."));
    }
    Ok(Value::Array(entries))
}

pub(crate) fn human_control(op: &str) -> bool {
    matches!(
        op,
        "ops_releases_deployment_policy"
            | "ops_releases_deployment_pause"
            | "ops_releases_deployment_cancel"
            | "ops_releases_deployment_request"
            | "ops_releases_deployment_stopMira"
    )
}
pub(super) fn schema(op: &str) -> Value {
    if op == "ops_releases_deployment_cancel" {
        object(json!({"id":{"type":"string","format":"uuid"}}), &["id"])
    } else if matches!(
        op,
        "ops_releases_deployment_request" | "ops_releases_deployment_stopMira"
    ) {
        admission::schema()
    } else {
        policy::schema(op)
    }
}
pub(super) async fn control(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if crate::is_external()
        || !crate::has_grant("updates:apply")
        || !crate::has_grant("jobs:run")
    {
        return Err(Error::forbidden(
            "A recently verified operator must confirm deployment.",
        ));
    }
    if op == "ops_releases_deployment_request" {
        return admission::request(pool, actor, input).await;
    }
    if op == "ops_releases_deployment_stopMira" {
        return repair::request(pool, actor, input).await;
    }
    if op == "ops_releases_deployment_cancel" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Cancel {
            id: Uuid,
        }
        let req: Cancel = serde_json::from_value(input)?;
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let updated=sqlx::query("UPDATE release_deployments SET state='cancelled',phase='cancelled',finished_at=now(),updated_at=now(),message='Cancelled before replacement started.' WHERE id=$1 AND state='waiting' AND finished_at IS NULL").bind(req.id).execute(&mut *tx).await?;
        if updated.rows_affected() != 1 {
            return Err(Error::conflict(
                "Only a deployment waiting for active work can be cancelled.",
            ));
        }
        audit(&mut tx, actor, "releases.cancelled", &req.id.to_string()).await?;
        tx.commit().await?;
        return Ok(crate::ops::responses::id(req.id));
    }
    if !crate::has_grant("updates:configure") {
        return Err(Error::forbidden(
            "Deployment policy changes require update configuration access.",
        ));
    }
    policy::change(pool, actor, op, input).await
}

pub(in crate::ops) fn require_mira_drain() -> Result<bool, Error> {
    let cfg = config::Deployment::load()?;
    let deployed = match std::env::var("HOMELAB_DASHBOARD_MIRA_DEPLOYED").as_deref() {
        Ok("true") => true,
        Ok("false") => false,
        Err(_) => cfg.targets.is_empty(),
        _ => return Err(Error::bad("Invalid Mira deployment setting.")),
    };
    Ok(deployed || cfg.targets.iter().any(|r| r.mira))
}
