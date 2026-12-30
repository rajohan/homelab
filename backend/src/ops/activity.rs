use super::jobs::{COLS, MESSAGE};
use crate::Error;
use chrono::{DateTime, SecondsFormat};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, QueryBuilder};
use std::collections::HashMap;
use uuid::Uuid;

fn state_message(phase: &str) -> Result<(&'static str, &'static str), Error> {
    Ok(match phase {
        "waiting" => ("queued", "Waiting for active work to finish."),
        "submitted" => ("running", "Proxmox is verifying the restart."),
        "verified" => ("succeeded", "Recovery verified by Proxmox."),
        "refused" => ("needs_review", "Restart was not started."),
        "unverified" => (
            "failed",
            "Recovery could not be verified. Inspect the target before retrying.",
        ),
        _ => return Err(Error::conflict("Unknown controller restart state.")),
    })
}

pub(super) struct AgentJob {
    receipt: Uuid,
    name: String,
}

/// Link jobs to the conversation owner without including unrelated machine activity.
pub(super) async fn agent_jobs(
    conn: &mut PgConnection,
    actor: &str,
    batch: Option<Uuid>,
) -> Result<HashMap<Uuid, AgentJob>, Error> {
    let Some(owner) = actor.strip_prefix("human:") else {
        return Ok(HashMap::new());
    };
    let jobs: Vec<(Uuid, Uuid, String)> = sqlx::query_as(include_str!("agent_jobs.sql"))
        .bind(owner)
        .bind(batch)
        .fetch_all(conn)
        .await?;
    Ok(jobs
        .into_iter()
        .map(|(id, receipt, name)| (id, AgentJob { receipt, name }))
        .collect())
}

pub(super) async fn read(
    pool: &PgPool,
    actor: &str,
    include_restarts: bool,
) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let agents = agent_jobs(&mut tx, actor, None).await?;
    let mut query = QueryBuilder::<Postgres>::new("WITH scope AS (SELECT ");
    query
        .push_bind(actor)
        .push("::text AS actor,")
        .push_bind(include_restarts)
        .push("::boolean AS restarts,")
        .push_bind(agents.keys().copied().collect::<Vec<_>>())
        .push("::uuid[] AS linked),");
    query.push(r#"batches AS MATERIALIZED (
          SELECT value,captured_at FROM operation_snapshots,scope WHERE scope.restarts AND key LIKE 'maintenance.batch:%'
          AND(value->>'phase' IN('waiting','running') OR captured_at>=now()-interval '15 minutes')
          AND(value->>'actor'=scope.actor OR(value->>'actor'='system:updates' AND EXISTS(
              SELECT 1 FROM job_runs WHERE id=(value->>'parent')::uuid AND (requested_by=scope.actor OR id=ANY(scope.linked)))))
        ),children AS MATERIALIZED (
          SELECT step->>'child' AS id,step->>'channel' AS channel FROM batches CROSS JOIN LATERAL jsonb_array_elements(value->'steps') step WHERE step ? 'child'
        ), entries AS (
          SELECT 'job' AS kind,to_jsonb(j) AS data,j.id::text AS id,j.state IN('queued','running') AS active,
              COALESCE(j."finishedAt",j."createdAt")::timestamptz AS changed FROM (SELECT "#);
    // Naming the finished states lets the finished_at index serve the recent runs.
    query.push(COLS).push(",").push(MESSAGE).push(r#" AS message FROM job_runs,scope WHERE (requested_by=scope.actor OR id=ANY(scope.linked)) AND
              (state IN('queued','running') OR (state IN('succeeded','failed','timed_out','cancelled') AND finished_at>=now()-interval '15 minutes'))
              AND NOT EXISTS(SELECT 1 FROM children WHERE channel='job' AND id=job_runs.id::text)) j
          UNION ALL SELECT 'batch',value,value->>'id',value->>'phase' IN('waiting','running'),captured_at FROM batches
          UNION ALL SELECT 'controller',jsonb_build_object('id',value->>'id','label',value->>'label','phase',value->>'phase','started',(value->>'started')::bigint),
              value->>'id',value->>'phase' IN('waiting','submitted'),captured_at FROM operation_snapshots s,scope WHERE scope.restarts AND key LIKE 'maintenance.proxmox.run:%'
              AND value->>'actor'=scope.actor AND (value->>'phase' IN('waiting','submitted') OR captured_at>=now()-interval '15 minutes')
              AND NOT EXISTS(SELECT 1 FROM children WHERE channel='controller' AND id=s.value->>'id')
        ) SELECT kind,data,changed::text FROM (
            (SELECT * FROM entries WHERE active ORDER BY changed DESC,id DESC LIMIT 1000) UNION ALL
            (SELECT * FROM entries WHERE NOT active ORDER BY changed DESC,id DESC LIMIT 5)
        ) visible ORDER BY active DESC,visible.changed DESC,id DESC"#);
    let rows: Vec<(String, Value, String)> =
        query.build_query_as().fetch_all(&mut *tx).await?;
    let steps = rows
        .iter()
        .filter(|(kind, _, _)| kind == "batch")
        .flat_map(|(_, data, _)| data["steps"].as_array().into_iter().flatten());
    let checks = super::maintenance::RestartChecks::load(&mut tx, steps.clone()).await?;
    let ids: Vec<Uuid> = steps
        .filter(|s| s["state"] == "running" && s["channel"] == "job")
        .filter_map(|s| s["child"].as_str()?.parse().ok())
        .collect();
    let messages = super::maintenance::messages(&mut tx, &ids).await?;
    tx.commit().await?;
    let mut jobs = Vec::new();
    let mut restarts = Vec::new();
    for (kind, mut r, changed) in rows {
        let agent = r["id"]
            .as_str()
            .and_then(|v| v.parse::<Uuid>().ok())
            .and_then(|id| agents.get(&id));
        if kind == "job" {
            if let Some(AgentJob { name, receipt }) = agent {
                r["receiptId"] = json!(receipt);
                r["label"] = json!(format!(
                    "{name} · {}",
                    r["label"].as_str().unwrap_or_default()
                ));
            }
            jobs.push(r);
            continue;
        }
        let phase = r["phase"].as_str().unwrap_or_default();
        let (state, message, label, at) = if kind == "controller" {
            let (state, message) = state_message(phase)?;
            (
                state,
                message.to_owned(),
                format!("Restart {}", r["label"].as_str().unwrap_or_default()),
                r["started"].as_i64().and_then(|s| s.checked_mul(1000)),
            )
        } else {
            let steps = r["steps"]
                .as_array()
                .ok_or_else(|| Error::conflict("Invalid restart batch."))?;
            let count = steps
                .iter()
                .filter(|s| {
                    matches!(s["state"].as_str(), Some("done" | "skipped" | "failed"))
                })
                .count();
            let mut lines = vec![format!("{count} of {} processed", steps.len())];
            for s in steps {
                if let Some((target, message)) =
                    super::maintenance::active_step(s, &messages)
                {
                    lines.push(format!("{target} · {message}"));
                }
            }
            let state = match phase {
                "complete" => "succeeded",
                "attention" => {
                    // A real failure takes priority over a manual prerequisite.
                    let step = steps
                        .iter()
                        .filter(|s| s["state"] == "failed")
                        .min_by_key(|s| !checks.attempted(s))
                        .ok_or_else(|| Error::conflict("Missing restart outcome."))?;
                    lines.push(format!(
                        "{} · {}",
                        step["label"].as_str().unwrap_or("Service"),
                        checks.reason(step)
                    ));
                    if checks.attempted(step) {
                        "failed"
                    } else {
                        "needs_review"
                    }
                }
                "waiting" => "queued",
                "running" => "running",
                _ => return Err(Error::conflict("Unknown restart batch state.")),
            };
            let label = if r["parent"].as_str().is_some() {
                "Post-update service restarts"
            } else {
                "Service restart batch"
            };
            (
                state,
                lines.join(" · "),
                agent.map_or_else(
                    || label.to_owned(),
                    |job| format!("{} · {label}", job.name),
                ),
                r["requested"].as_i64(),
            )
        };
        let created = at
            .and_then(DateTime::from_timestamp_millis)
            .ok_or_else(|| Error::conflict("Invalid restart timestamp."))?;
        restarts.push(json!({"kind":kind,"id":r["id"],"receiptId":agent.map(|a| a.receipt),"state":state,"message":message,"label":label,
            "createdAt":created.to_rfc3339_opts(SecondsFormat::Millis,true),"finishedAt":if matches!(state,"running"|"queued"){None}else{Some(changed)}}));
    }
    Ok(json!({"runs":jobs,"restarts":restarts}))
}
