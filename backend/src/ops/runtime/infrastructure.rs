use super::Claim;
use crate::{
    Error,
    ops::{
        availability::archive,
        history,
        http::{Endpoint, failed},
        inventory, metrics,
    },
};
use chrono::{SecondsFormat, Utc};
use serde_json::json;
use sqlx::PgPool;
use tokio::time::{Duration, Instant, timeout_at};

pub(super) async fn collect(
    pool: &PgPool,
    claim: &Claim,
    source: &Endpoint,
) -> Result<(), Error> {
    claim
        .progress(
            pool,
            "Collecting infrastructure measurements and inventory.",
        )
        .await?;
    let previous = history::saved(pool).await?.unwrap_or_default();
    let (reachable, total, firing, inventory) = tokio::try_join!(
        metrics::aggregate(source, "sum(up == 1)"),
        metrics::aggregate(source, "count(up)"),
        metrics::aggregate(
            source,
            r#"sum(ALERTS{alertstate="firing",alertname!="Watchdog"})"#
        ),
        inventory::collect(source, &previous)
    )?;
    let captured = Utc::now();
    let summary = json!({"capturedAt":captured.to_rfc3339_opts(SecondsFormat::Millis,true),"reachableTargets":reachable.unwrap_or(0),
        "totalTargets":total.ok_or_else(failed)?,"firingAlerts":firing});
    let deadline = Instant::now() + Duration::from_secs(5);
    let (checkpoint, recovery) = tokio::join!(
        timeout_at(deadline, archive::checkpoint(source, &inventory)),
        archive::backfill(pool, source, &inventory, deadline)
    );
    let checkpoint = checkpoint.ok().and_then(Result::ok);
    if checkpoint.is_none() {
        claim
            .progress(pool, "Availability checkpoint unavailable for this minute.")
            .await?;
    }
    let (days, failed) = recovery.unwrap_or((vec![], true));
    if failed {
        claim
            .progress(
                pool,
                "Some availability history will be retried on a later run.",
            )
            .await?;
    }
    claim
        .progress(pool, "Saving the infrastructure snapshot.")
        .await?;
    let mut tx = claim.transaction(pool).await?;
    if let Some(value) = checkpoint {
        value.save(&mut tx).await?;
    }
    archive::save_backfill(&mut tx, days).await?;
    for (key, value) in [
        ("infrastructure", summary),
        ("infrastructure.inventory", inventory),
    ] {
        sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES($1,$2,($2->>'capturedAt')::timestamptz) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at")
            .bind(key).bind(value).execute(&mut *tx).await?;
    }
    crate::events::append(
        &mut tx,
        "system:operations",
        "infrastructure.observed",
        "infrastructure",
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
