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
    loop {
        let mut tx = claim.transaction(pool).await?;
        let removed=sqlx::query("DELETE FROM availability_days WHERE (kind,resource,day) IN(SELECT kind,resource,day FROM availability_days WHERE day<(now() AT TIME ZONE 'UTC')::date-date '1970-01-01'-365 LIMIT 2000)").execute(&mut *tx).await?;
        sqlx::query("DELETE FROM availability_backfill c WHERE next_day<(now() AT TIME ZONE 'UTC')::date-date '1970-01-01'-365 AND NOT EXISTS(SELECT 1 FROM availability_days d WHERE d.kind=c.kind AND d.resource=c.resource)").execute(&mut *tx).await?;
        let mut more = removed.rows_affected() == 2000;
        for (query, limit) in [
            (
                "DELETE FROM homelab_domain_events WHERE id IN(SELECT id FROM homelab_domain_events WHERE occurred_at<now()-make_interval(days=>$1) ORDER BY occurred_at,id LIMIT 2000)",
                2000,
            ),
            (
                "DELETE FROM operation_audit WHERE id IN(SELECT id FROM operation_audit WHERE created_at<now()-make_interval(days=>$1) LIMIT 5000)",
                5000,
            ),
            (
                "DELETE FROM operation_snapshots WHERE key IN(SELECT key FROM operation_snapshots WHERE key LIKE 'maintenance.batch:%' AND value->>'phase' IN('complete','attention') AND captured_at<now()-make_interval(days=>$1) LIMIT 1000)",
                1000,
            ),
            (
                "DELETE FROM operational_incidents WHERE id IN(SELECT id FROM operational_incidents WHERE state='resolved' AND resolved_at<now()-make_interval(days=>$1) ORDER BY id LIMIT 1000)",
                1000,
            ),
            (
                "DELETE FROM dashboard_notifications WHERE id IN(SELECT id FROM dashboard_notifications WHERE created_at<now()-make_interval(days=>$1) ORDER BY id LIMIT 1000)",
                1000,
            ),
        ] {
            let count = sqlx::query(query)
                .bind(days)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            more |= count == limit;
        }
        tx.commit().await?;
        if !more {
            break;
        }
    }
    // Removing runs changes the job counts, which change only under the queue lock. Its
    // own transactions keep that lock off the batches of the other tables.
    loop {
        let mut tx = claim.queue_transaction(pool).await?;
        let removed=sqlx::query("DELETE FROM job_runs WHERE id IN(SELECT id FROM job_runs WHERE state IN('succeeded','failed','timed_out','cancelled') AND finished_at<now()-make_interval(days=>$1) LIMIT 1000)")
            .bind(days).execute(&mut *tx).await?.rows_affected();
        tx.commit().await?;
        if removed < 1000 {
            break;
        }
    }
    claim
        .progress(pool, "Operational history cleanup completed.")
        .await
}
