use super::claims::Claim;
use crate::Error;
use sqlx::PgPool;
use uuid::Uuid;

pub(super) const DEFINITION: &str = concat!(
    r#"{"key":"system.retention","label":"Clean expired operational history","#,
    r#""description":"Remove expired completed runs, audit records and stale worker metadata within the retention policy.","#,
    r#""resourceClass":"light","capability":"operations:maintain","resourceKeys":["maintenance:operations"],"#,
    r#""timeoutMs":30000,"attemptLimit":3,"retrySafe":true,"intervalSeconds":3600}"#
);

/// Batch each table so large archives can be collected while the claim is still renewable.
pub(super) async fn run(pool: &PgPool, claim: &Claim, days: i32) -> Result<(), Error> {
    claim
        .progress(
            pool,
            "Removing expired operational history and stale worker metadata.",
        )
        .await?;
    let mut tx = claim.transaction(pool).await?;
    let retired:Vec<Uuid>=sqlx::query_scalar("SELECT id FROM workers WHERE draining OR heartbeat_at<now()-interval '5 minutes' ORDER BY heartbeat_at LIMIT 1000 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    if !retired.is_empty() {
        sqlx::query("WITH retired AS (DELETE FROM workers w WHERE id=ANY($1) AND (draining OR heartbeat_at<now()-interval '5 minutes') AND NOT EXISTS(SELECT FROM job_runs WHERE worker_id=w.id AND state='running') RETURNING id)
            DELETE FROM operation_snapshots WHERE key IN (SELECT 'worker.catalog:' || id::text FROM retired)")
            .bind(&retired).execute(&mut *tx).await?;
    }
    sqlx::query(
        "DELETE FROM operation_rate_windows WHERE expires_at<now()-interval '1 day'",
    )
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    // Finish each table independently. A busy event stream must not make us
    // recheck a full year of availability data for every 2,000 events.
    let availability = drain(pool, claim, 365, 2000,
        "DELETE FROM availability_days WHERE (kind,resource,day) IN (
                SELECT kind,resource,day FROM availability_days
                WHERE day < (now() AT TIME ZONE 'UTC')::date - date '1970-01-01' - $1 LIMIT $2)",
    ).await?;
    let events = drain(pool, claim, days, 2000,
        "DELETE FROM homelab_domain_events WHERE id IN (
                SELECT id FROM homelab_domain_events WHERE occurred_at < now()-make_interval(days=>$1)
                ORDER BY occurred_at,id LIMIT $2)",
    ).await?;
    let audit = drain(pool, claim, days, 5000,
        "DELETE FROM operation_audit WHERE id IN (
                SELECT id FROM operation_audit WHERE created_at < now()-make_interval(days=>$1) LIMIT $2)",
    ).await?;
    let batches = drain(
        pool,
        claim,
        days,
        100,
        include_str!("expire_restart_batches.sql"),
    )
    .await?;
    let incidents = drain(
        pool,
        claim,
        days,
        1000,
        "DELETE FROM operational_incidents WHERE id IN (
                SELECT id FROM operational_incidents WHERE state='resolved'
                AND resolved_at < now()-make_interval(days=>$1) ORDER BY id LIMIT $2)",
    )
    .await?;
    // An operator edit detaches a window from both automatic closing and retention.
    let windows = drain(pool, claim, days, 1000,
        "DELETE FROM mira_calendar_events WHERE maintenance_source IS NOT NULL AND id IN (
                SELECT id FROM mira_calendar_events WHERE maintenance_source IS NOT NULL
                AND ends_at < now()-make_interval(days=>$1) ORDER BY id LIMIT $2)",
    ).await?;
    let notices = drain(pool, claim, days, 1000,
        "DELETE FROM dashboard_notifications WHERE id IN (
                SELECT id FROM dashboard_notifications WHERE created_at < now()-make_interval(days=>$1)
                ORDER BY id LIMIT $2)",
    ).await?;

    let mut tx = claim.transaction(pool).await?;
    sqlx::query("DELETE FROM availability_backfill c
                WHERE next_day < (now() AT TIME ZONE 'UTC')::date - date '1970-01-01' - 365
                AND NOT EXISTS(SELECT 1 FROM availability_days d WHERE d.kind=c.kind AND d.resource=c.resource)")
                .execute(&mut *tx).await?;
    tx.commit().await?;
    claim
        .progress(pool, &format!("Removed {events} events and {audit} audit records. Cleaning completed jobs."))
        .await?;
    // Removing runs changes the job counts, which change only under the queue lock. Its
    // own transactions keep that lock off the batches of the other tables.
    let mut jobs = 0;
    loop {
        let mut tx = claim.queue_transaction(pool).await?;
        let removed=sqlx::query("DELETE FROM job_runs WHERE id IN(SELECT id FROM job_runs WHERE state IN('succeeded','failed','timed_out','cancelled') AND finished_at<now()-make_interval(days=>$1) LIMIT 1000)")
            .bind(days).execute(&mut *tx).await?.rows_affected();
        tx.commit().await?;
        jobs += removed;
        if removed < 1000 {
            break;
        }
    }
    claim.summary(&format!(
        "Removed {jobs} jobs, {events} events, {audit} audit records, {notices} notifications, {incidents} incidents, {batches} restart batches, {windows} automatic maintenance windows and {availability} daily availability records."
    ))
}

/// Commit each batch separately and renew ownership checks between batches.
/// Job rows use the queue lock instead and are collected separately.
async fn drain(
    pool: &PgPool,
    claim: &Claim,
    days: i32,
    limit: i64,
    query: &'static str,
) -> Result<u64, Error> {
    let mut total = 0;
    loop {
        let mut tx = claim.transaction(pool).await?;
        let count = sqlx::query(query)
            .bind(days)
            .bind(limit)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        tx.commit().await?;
        total += count;
        if count < limit as u64 {
            return Ok(total);
        }
    }
}
