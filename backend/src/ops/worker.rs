use super::{audit, lock_queue};
use crate::Error;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;

pub(super) async fn overview(pool: &PgPool) -> Result<Value, Error> {
    let mut query = sqlx::QueryBuilder::new(
        r#"
        SELECT jsonb_build_object(
            'workers', COALESCE((SELECT jsonb_agg(to_jsonb(w) ORDER BY w."heartbeatAt"::timestamptz DESC) FROM (
                SELECT id, version, heartbeat_at::text AS "heartbeatAt", started_at::text AS "startedAt",
                    capacity, reserved_capacity AS "reservedCapacity", draining,
                    heartbeat_at > now()-interval '30 seconds' AND NOT draining AS online,
                    (SELECT count(*)::int FROM job_runs WHERE worker_id=workers.id AND state='running') AS active
                FROM workers WHERE heartbeat_at>now()-interval '5 minutes'
                    OR EXISTS (SELECT 1 FROM job_runs WHERE worker_id=workers.id AND state='running')
                ORDER BY heartbeat_at DESC LIMIT 20) w), '[]'::jsonb),
            'counts', COALESCE((SELECT jsonb_agg(to_jsonb(c)) FROM (
                SELECT state, count::int AS count FROM job_run_counts WHERE count>0) c), '[]'::jsonb),
            'control', COALESCE((SELECT jsonb_build_object('paused',paused,'version',version,
                'updatedAt',updated_at::text,'updatedBy',updated_by) FROM worker_control WHERE id=1),
                '{"paused":false,"version":1,"updatedAt":null,"updatedBy":null}'::jsonb),
            'failuresLastDay', (SELECT count(*) FROM job_runs WHERE "#,
    );
    super::jobs::failures(&mut query, true);
    query.push(r#"),
            'oldestQueuedAt', (SELECT min(created_at)::text FROM job_runs WHERE state='queued')
        )"#);
    Ok(query.build_query_scalar().fetch_one(pool).await?)
}

pub(super) async fn set_paused(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Pause {
        version: i32,
        paused: bool,
    }
    let request: Pause = serde_json::from_value(input)?;
    if request.version < 1 {
        return Err(Error::bad("Invalid worker control version."));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    sqlx::query("INSERT INTO worker_control (id) VALUES (1) ON CONFLICT DO NOTHING")
        .execute(&mut *tx)
        .await?;
    let affected = sqlx::query("UPDATE worker_control SET paused=$1,version=version+1,updated_at=now(),updated_by=$2 WHERE id=1 AND version=$3")
        .bind(request.paused).bind(actor).bind(request.version).execute(&mut *tx).await?.rows_affected();
    if affected == 0 {
        return Err(Error::conflict(
            "Worker control changed. Refresh before trying again.",
        ));
    }
    audit(
        &mut tx,
        actor,
        if request.paused {
            "worker.paused"
        } else {
            "worker.resumed"
        },
        "worker",
    )
    .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::ok())
}
