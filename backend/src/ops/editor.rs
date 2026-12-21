//! Import only the latest confirmed profile. Queue records carry a revision,
//! never settings, extension contents or the paired computer credential.
use super::{
    host, lock_queue,
    registry::{Definition, enqueue_integration},
    runtime::{Registry, claims::Claim},
    updates::config::{self, Driver, Target},
};
use crate::{Error, companion::workstation};
use homelab_versions::editor_sync::{LEGACY, Outcome, Report, Request};
use serde_json::json;
use sqlx::{PgPool, Row, types::Json};
use std::time::Duration;
use uuid::Uuid;

pub(crate) const JOB: &str = "computers.editor-sync";

fn target() -> Result<Option<Target>, Error> {
    Ok(config::load()?.targets.into_iter().find(|t| {
        t.id == "main-apt"
            && t.source == "main"
            && matches!(t.driver, Driver::Apt)
            && t.sudo
            && t.user == "homelab-updater"
    }))
}

pub(super) fn register(entries: &mut Registry) -> Result<(), Error> {
    if workstation::owner().is_none() {
        return Ok(());
    }
    let Some(main) = target()? else {
        return Ok(());
    };
    Definition {
        key: JOB.into(),
        label: "Sync VS Code settings".into(),
        description: "Apply portable settings and approved extensions to code-server."
            .into(),
        resource_class: "host-heavy".into(),
        capability: "computers:editor".into(),
        resource_keys: main.resource_keys(),
        timeout_ms: 360_000,
        attempt_limit: 1,
        retry_safe: false,
        interval_seconds: None,
        admission: Some("integration".into()),
    }
    .register(entries)
}

pub(super) async fn reconcile(
    pool: &PgPool,
    job: &Definition,
    raw: &str,
) -> Result<(), Error> {
    let Some(owner) = workstation::owner() else {
        return Ok(());
    };
    let revision:Option<Uuid>=sqlx::query_scalar("SELECT e.revision FROM mira_editor_sync e JOIN mira_computers c
        ON c.id=e.computer_id AND c.owner=e.owner AND c.connection_id=e.connection_id
        WHERE e.owner=$1 AND e.next_attempt_at<=now() AND e.profile IS NOT NULL AND e.issue IS NULL
          AND c.state='paired' AND c.expires_at>now() AND c.connection_expires_at>now() AND c.companion_version=$2")
        .bind(owner).bind(env!("CARGO_PKG_VERSION")).fetch_optional(pool).await?;
    let Some(revision) = revision else {
        return Ok(());
    };
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let busy:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM job_runs WHERE action=$1 AND state IN ('queued','running'))
        OR EXISTS(SELECT FROM worker_control WHERE id=1 AND paused)
        OR EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL)
        OR EXISTS(SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active')")
        .bind(JOB).fetch_one(&mut *tx).await?;
    if busy {
        return Ok(());
    }
    match enqueue_integration(
        &mut tx,
        job,
        raw,
        "system:scheduler",
        &format!("editor:{}", Uuid::now_v7()),
        &json!({"revision":revision}),
        &job.label,
    )
    .await
    {
        Ok(_) => tx.commit().await?,
        Err(e) if e.0 == axum::http::StatusCode::TOO_MANY_REQUESTS => (),
        Err(e) => return Err(e),
    }
    Ok(())
}

pub(super) async fn sync(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    let owner = workstation::owner()
        .ok_or_else(|| Error::precondition("Editor sync is not configured."))?;
    let main = target()?
        .ok_or_else(|| Error::precondition("Main is not configured for editor sync."))?;
    let revision: Uuid = serde_json::from_value(claim.payload["revision"].clone())?;
    claim
        .progress(pool, "Checking the Windows source and approved extensions.")
        .await?;
    let mut tx = claim.transaction(pool).await?;
    // Leave a bounded recovery delay if the worker is stopped after dispatch.
    let row=sqlx::query("UPDATE mira_editor_sync e SET next_attempt_at=now()+interval '30 minutes',failed=true
        FROM mira_computers c WHERE e.revision=$1 AND e.owner=$2 AND c.id=e.computer_id AND c.owner=e.owner
          AND c.state='paired' AND c.platform='win32' AND c.expires_at>clock_timestamp()
          AND c.connection_id=e.connection_id AND c.connection_expires_at>clock_timestamp() AND c.companion_version=$3
          AND e.next_attempt_at<=now() AND e.profile IS NOT NULL AND e.issue IS NULL
        RETURNING e.activation,e.profile,e.decisions,e.applied_at IS NULL AS initial")
        .bind(revision).bind(&owner).bind(env!("CARGO_PKG_VERSION")).fetch_optional(&mut *tx).await?;
    tx.commit().await?;
    let Some(row) = row else {
        return claim.summary("Skipped because the source changed or disconnected.");
    };
    let request = Request {
        // Keep the device's grant out of the code-server account.
        activation: super::sha256(row.try_get::<Uuid, _>("activation")?.as_bytes()),
        initial: row.try_get("initial")?,
        profile: row.try_get::<Json<_>, _>("profile")?.0,
        decisions: row.try_get::<Json<_>, _>("decisions")?.0,
    };
    if !request.valid() {
        return Err(Error::precondition("Check the portable editor profile."));
    }
    let input = serde_json::to_value(&request)?;
    let report: Report = serde_json::from_value(
        claim
            .wait_for_host(
                pool,
                "Applying portable settings and checking extensions on Main",
                host::call(&main, "code-server-sync", &input, Duration::from_secs(340)),
            )
            .await?,
    )?;
    let mut decisions = request.decisions;
    for id in &report.existing {
        if request.initial
            && LEGACY.contains(&id.as_str())
            && request.profile.extensions.contains_key(id)
        {
            decisions.entry(id.clone()).or_insert(true);
        }
    }
    let retry = if report.extensions.values().any(|v| *v == Outcome::Waiting) {
        30
    } else if report.extensions.values().any(|v| *v == Outcome::Failed) {
        1800
    } else {
        43_200
    };
    let mut tx = claim.transaction(pool).await?;
    let saved=sqlx::query("UPDATE mira_editor_sync SET report=$2,decisions=$3,failed=false,applied_at=now(),
            next_attempt_at=clock_timestamp()+make_interval(secs=>$4) WHERE revision=$1")
        .bind(revision).bind(Json(&report)).bind(Json(decisions)).bind(f64::from(retry)).execute(&mut *tx).await?;
    tx.commit().await?;
    if saved.rows_affected() == 0 {
        return claim.summary("The source changed during sync. The next check will use its current profile.");
    }
    let pending = report
        .extensions
        .values()
        .filter(|state| !matches!(state, Outcome::Installed | Outcome::Managed))
        .count();
    claim.summary(&format!("Settings changed: {}. Settings removed: {}. Extensions installed or updated: {}. Extensions removed: {}. Pending: {pending}.",
        report.changed,report.removed,report.installed,report.uninstalled))
}
