use super::{Claim, Registry};
use crate::{
    Error,
    ops::{http::Endpoint, registry::Definition},
};
use serde_json::Value;
use sqlx::PgPool;

// The serialized descriptor is also the idempotency input for pre-1.0 queued work.
const DEFINITIONS: &[(&str, &str)] = &[
    (
        "METRICS",
        r#"{"key":"infrastructure.metrics","label":"Refresh infrastructure summary","description":"Collect a bounded monitoring snapshot without changing any monitored service.","resourceClass":"network","capability":"infrastructure:refresh","resourceKeys":["snapshot:infrastructure"],"timeoutMs":20000,"attemptLimit":3,"retrySafe":true,"intervalSeconds":60}"#,
    ),
    (
        "METRICS",
        r#"{"key":"backups.status","label":"Refresh backup status","description":"Read backup completion, verification and freshness from monitoring.","resourceClass":"network","capability":"backups:refresh","resourceKeys":["snapshot:backups"],"timeoutMs":20000,"attemptLimit":3,"retrySafe":true,"intervalSeconds":60}"#,
    ),
    (
        "ALERTMANAGER",
        r#"{"key":"monitoring.alerts","label":"Refresh monitoring incidents","description":"Synchronize active, suppressed and resolved monitoring incidents.","resourceClass":"network","capability":"alerts:refresh","resourceKeys":["snapshot:alerts"],"timeoutMs":20000,"attemptLimit":3,"retrySafe":true,"intervalSeconds":60}"#,
    ),
    (
        "RULES",
        r#"{"key":"monitoring.rules","label":"Refresh monitoring rules","description":"Read rule states and evaluation health.","capability":"alerts:refresh","intervalSeconds":60,"resourceClass":"network","resourceKeys":["snapshot:monitoring.rules"],"timeoutMs":30000,"attemptLimit":3,"retrySafe":true}"#,
    ),
    (
        "PBS",
        r#"{"key":"backups.catalog","label":"Refresh backup snapshots","description":"Read snapshot sizes, protection and verification metadata.","capability":"backups:refresh","intervalSeconds":300,"resourceClass":"network","resourceKeys":["snapshot:backups.catalog"],"timeoutMs":30000,"attemptLimit":3,"retrySafe":true}"#,
    ),
];

pub(super) fn register(registry: &mut Registry) -> Result<(), Error> {
    for &(kind, raw) in DEFINITIONS {
        if Endpoint::optional(kind)?.is_some() {
            let def: Definition = serde_json::from_str(raw)?;
            registry.insert(def.key.clone(), (def, raw.to_owned()));
        }
    }
    Ok(())
}

/// Exercise the actual readers without queuing a job or replacing a snapshot.
/// None means unconfigured. An empty measurement is distinct from a failed read.
pub(crate) async fn check_connection(kind: &'static str) -> Result<Option<bool>, Error> {
    let Some(source) = Endpoint::optional(kind)? else {
        return Ok(None);
    };
    let populated = match kind {
        "METRICS" => {
            let rows = crate::ops::metrics::instant(
                &source,
                "count(last_over_time(node_boot_time_seconds[3m]))",
                true,
                None,
            )
            .await?;
            match rows.as_slice() {
                [] => false,
                [row]
                    if crate::ops::metrics::fresh(
                        chrono::Utc::now().timestamp() as f64,
                        row.value.0,
                    ) =>
                {
                    row.value
                        .1
                        .parse::<u64>()
                        .map_err(|_| crate::ops::http::failed())?
                        > 0
                }
                _ => return Err(crate::ops::http::failed()),
            }
        }
        "LOGS" => crate::ops::logs::check_connection(&source).await?,
        "ALERTMANAGER" => {
            super::monitoring::check_alerts(&source).await?;
            true
        }
        "RULES" => super::monitoring::rules(&source).await?["rules"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "PBS" => super::backups::catalog(&source).await?["snapshots"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        _ => return Err(Error::bad("Unknown connection.")),
    };
    Ok(Some(populated))
}

pub(super) async fn store(
    pool: &PgPool,
    claim: &Claim,
    key: &str,
    data: Value,
) -> Result<(), Error> {
    let mut tx = claim.transaction(pool).await?;
    // Scheduled PBS reads can overlap a manual operation. A slow older read
    // must never replace the catalog fetched after the operation.
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,now())
        ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at
        WHERE excluded.key <> 'backups.catalog' OR operation_snapshots.value->>'capturedAt' IS NULL
        OR operation_snapshots.value->>'capturedAt' <= excluded.value->>'capturedAt'")
        .bind(key).bind(data).execute(&mut *tx).await?;
    let kind = match key {
        "backups" | "backups.catalog" => "backups.observed",
        "homelab.dependencies" => "updates.dependencies",
        "homelab.release" | "homelab.prerelease" => "releases.observed",
        "monitoring.rules" => "alerts.rules",
        _ => return Err(Error::bad("Unexpected collector snapshot key.")),
    };
    crate::events::append(&mut tx, "system:operations", kind, key).await?;
    tx.commit().await?;
    Ok(())
}

pub(super) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    crate::ops::empty(&claim.payload)?;
    if claim.action == "infrastructure.metrics" {
        let endpoint = Endpoint::optional("METRICS")?
            .ok_or_else(|| Error::precondition("Monitoring is not configured."))?;
        return super::infrastructure::collect(pool, claim, &endpoint).await;
    }
    let (kind, begin, end) = match claim.action.as_str() {
        "backups.status" => (
            "METRICS",
            "Reading backup and verification status.",
            "Backup status refreshed.",
        ),
        "backups.catalog" => (
            "PBS",
            "Read snapshot sizes, protection and verification metadata.",
            "Inventory refreshed.",
        ),
        "monitoring.rules" => (
            "RULES",
            "Read rule states and evaluation health.",
            "Inventory refreshed.",
        ),
        "monitoring.alerts" => (
            "ALERTMANAGER",
            "Reading current monitoring incidents.",
            "Monitoring incidents synchronized.",
        ),
        _ => return Err(Error::missing("The worker does not support this job.")),
    };
    let source = Endpoint::optional(kind)?
        .ok_or_else(|| Error::precondition("The integration is not configured."))?;
    claim.progress(pool, begin).await?;
    match kind {
        "METRICS" => {
            let previous = sqlx::query_scalar(
                "SELECT value FROM operation_snapshots WHERE key='backups'",
            )
            .fetch_optional(pool)
            .await?;
            store(
                pool,
                claim,
                "backups",
                super::backups::status(&source, previous).await?,
            )
            .await?;
        }
        "PBS" => {
            store(
                pool,
                claim,
                "backups.catalog",
                super::backups::catalog(&source).await?,
            )
            .await?
        }
        "RULES" => {
            store(
                pool,
                claim,
                "monitoring.rules",
                super::monitoring::rules(&source).await?,
            )
            .await?
        }
        _ => super::monitoring::sync(pool, claim, &source).await?,
    }
    claim.summary(end)
}
