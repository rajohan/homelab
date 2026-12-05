use super::{
    audit, lock_queue, object,
    page::{self, Cursor, Field, Kind, Sort},
};
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder, Row};
use uuid::Uuid;

pub(super) const MESSAGE: &str = include_str!("queue_message.sql");
pub(super) const COLS: &str = r#"id, action,label,resource_class AS "resourceClass",state,attempt,attempt_limit AS "attemptLimit",
        requested_by AS "requestedBy",created_at::text AS "createdAt",started_at::text AS "startedAt",
        finished_at::text AS "finishedAt",cancel_requested AS "cancelRequested""#;
const FIELDS: &[&str] = &["job", "state", "size", "attempt", "time", "actor"];

pub(super) fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    match op {
        "ops_jobs_activity" => object(json!({}), &[]),
        "ops_jobs_list" => {
            let mut args = page::params(FIELDS);
            args["before"] = id;
            args["action"] = json!({"type":"string","minLength":1,"maxLength":80});
            args["view"] = json!({"enum":["active","recent","all"]});
            object(args, &[])
        }
        "ops_jobs_detail" => object(
            json!({"id":id,"before":id,"limit":{"type":"integer","minimum":1,"maximum":100}}),
            &["id"],
        ),
        "ops_jobs_cancel" => object(json!({"id":id}), &["id"]),
        "ops_jobs_run" => object(
            json!({"action":{"type":"string","minLength":1,"maxLength":80},"requestId":id,"payload":{"type":"object"}}),
            &["action", "requestId"],
        ),
        _ => unreachable!(),
    }
}

fn field(key: &str) -> Result<Field, Error> {
    let (sql, kind) = match key {
        "job" => ("lower(label)", Kind::Text),
        "state" => ("state", Kind::Text),
        "size" => ("resource_class", Kind::Text),
        "attempt" => ("attempt", Kind::Number),
        "time" => ("created_at", Kind::Timestamp),
        "actor" => (
            "lower(CASE WHEN starts_with(requested_by, 'human:') THEN 'User: ' || substring(requested_by FROM 7) ELSE requested_by END)",
            Kind::Text,
        ),
        _ => return Err(Error::bad("Unknown job sort column.")),
    };
    Ok(Field {
        sql,
        kind,
        nullable: false,
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct JobList {
    limit: Option<i32>,
    before: Option<Uuid>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
    action: Option<String>,
    view: Option<String>,
}

async fn list(pool: &PgPool, req: JobList) -> Result<Value, Error> {
    let n = page::limit(req.limit)?;
    let by = req.sort.as_ref().map(|sort| field(&sort.id)).transpose()?;
    let mut q = QueryBuilder::<Postgres>::new(
        "SELECT to_jsonb(r) - '__key' AS data, to_jsonb(r.__key) AS key FROM (SELECT ",
    );
    q.push(COLS)
        .push(",")
        .push(MESSAGE)
        .push(" AS message,")
        .push(by.as_ref().map_or("id", |f| f.sql))
        .push(" AS __key FROM job_runs WHERE true");
    if let Some(action) = req.action {
        if action.is_empty() || action.encode_utf16().count() > 80 {
            return Err(Error::bad("Invalid job action."));
        }
        q.push(" AND action=").push_bind(action);
    }
    match req.view.as_deref().unwrap_or("all") {
        "active" => {
            q.push(" AND state IN ('queued','running')");
        }
        "recent" => {
            q.push(" AND state NOT IN ('queued','running')");
        }
        "all" => {}
        _ => return Err(Error::bad("Invalid job history view.")),
    }
    if let (Some(sort), Some(f)) = (&req.sort, &by) {
        page::seek(&mut q, sort, req.cursor.as_ref(), f)?;
        page::order(&mut q, sort, f);
    } else {
        if let Some(before) = req.before {
            q.push(" AND id<").push_bind(before);
        }
        q.push(" ORDER BY id DESC");
    }
    let direction = req.sort.as_ref().map_or("DESC", |s| s.direction.sql());
    q.push(" LIMIT ")
        .push_bind(n + 1)
        .push(") r ORDER BY r.__key ")
        .push(direction)
        .push(",r.id ")
        .push(direction);
    let rows = q.build().fetch_all(pool).await?;
    let mut sort_cursor = Value::Null;
    let mut next = Value::Null;
    let mut runs = Vec::with_capacity(rows.len().min(n as usize));
    for row in rows.iter().take(n as usize) {
        let data: Value = row.try_get("data")?;
        if runs.len() + 1 == n as usize {
            if let Some(sort) = &req.sort {
                if rows.len() > n as usize {
                    let key: Value = row.try_get("key")?;
                    sort_cursor = json!({"id":data["id"],"sort":sort,"value":key});
                }
            } else {
                next = data["id"].clone();
            }
        }
        runs.push(data);
    }
    Ok(json!({"runs":runs,"nextCursor":next,"nextSortCursor":sort_cursor}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Detail {
    id: Uuid,
    before: Option<Uuid>,
    limit: Option<i32>,
}

fn bounded(s: Option<&str>, max: usize) -> bool {
    s.is_some_and(|s| !s.is_empty() && s.encode_utf16().count() <= max)
}

fn public_results(values: &Value) -> bool {
    values.as_array().is_some_and(|rows| {
        rows.len() <= 400
            && rows.iter().all(|row| {
                row.as_object().is_some_and(|obj| {
                    obj.len() == 6
                        && [
                            "label",
                            "operation",
                            "installed",
                            "health",
                            "rebootRequired",
                            "warnings",
                        ]
                        .iter()
                        .all(|s| obj.contains_key(*s))
                }) && bounded(row["label"].as_str(), 255)
                    && matches!(
                        row["operation"].as_str(),
                        Some(
                            "update"
                                | "service-restart"
                                | "host-restart"
                                | "restart-not-started"
                        )
                    )
                    && (row["installed"].is_null()
                        || bounded(row["installed"].as_str(), 300))
                    && matches!(
                        row["health"].as_str(),
                        Some("passed" | "not-checked" | "preserved-stopped")
                    )
                    && (row["rebootRequired"].is_null()
                        || row["rebootRequired"].is_boolean())
                    && row["warnings"].as_array().is_some_and(|w| {
                        w.len() <= 10 && w.iter().all(|s| bounded(s.as_str(), 500))
                    })
            })
    })
}

async fn detail(pool: &PgPool, req: Detail) -> Result<Value, Error> {
    let n = page::limit(req.limit)?;
    let mut sql = QueryBuilder::<Postgres>::new("SELECT to_jsonb(r) FROM (SELECT ");
    sql.push(COLS).push(",").push(MESSAGE).push(r#" AS message,
        resource_keys AS "resourceKeys",timeout_ms AS "timeoutMs",retry_safe AS "retrySafe",results,
        (SELECT max(created_at)::text FROM operation_audit WHERE target=job_runs.id::text AND action='jobs.progress' AND created_at>=job_runs.started_at) AS "lastProgressAt",
        COALESCE(lease_expires_at>now() AND EXISTS(SELECT 1 FROM workers WHERE workers.id=job_runs.worker_id AND heartbeat_at>now()-interval '30 seconds'),false) AS responding
        FROM job_runs WHERE id="#).push_bind(req.id).push(") r");
    let run: Value = sql
        .build_query_scalar()
        .fetch_optional(pool)
        .await?
        .ok_or_else(|| {
            Error::missing("This run was not found or its history has expired.")
        })?;
    if !public_results(&run["results"]) {
        return Err(crate::Error(
            axum::http::StatusCode::INTERNAL_SERVER_ERROR,
            "The stored job result is invalid.".into(),
        ));
    }
    let events:Vec<Value>=sqlx::query_scalar(r#"SELECT to_jsonb(e) FROM (
        SELECT id,actor,action,COALESCE(message,CASE WHEN $2 IN ('failed','timed_out','cancelled') AND id=(
            SELECT id FROM operation_audit WHERE target=$1 AND action='jobs.' || $2 ORDER BY created_at DESC,id DESC LIMIT 1) THEN $3::text END) AS message,
            created_at::text AS "createdAt" FROM operation_audit WHERE target=$1 AND ($4::uuid IS NULL OR id<$4) ORDER BY id DESC LIMIT $5
        ) e ORDER BY e.id DESC"#).bind(req.id.to_string()).bind(run["state"].as_str()).bind(run["message"].as_str()).bind(req.before).bind(n).fetch_all(pool).await?;
    let next = events
        .last()
        .filter(|_| events.len() == n as usize)
        .map(|e| &e["id"]);
    Ok(json!({"run":run,"events":events,"nextCursor":next}))
}

pub(super) async fn call(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "ops_jobs_activity" => {
            super::empty(&input)?;
            super::activity::read(pool, actor, crate::has_grant("updates:read")).await
        }
        "ops_jobs_list" => list(pool, serde_json::from_value(input)?).await,
        "ops_jobs_detail" => detail(pool, serde_json::from_value(input)?).await,
        "ops_jobs_cancel" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Select {
                id: Uuid,
            }
            let Select { id } = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            lock_queue(&mut tx).await?;
            let updated=sqlx::query("UPDATE job_runs SET cancel_requested=true,state=CASE WHEN state='queued' THEN 'cancelled' ELSE state END,finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END WHERE id=$1 AND state IN ('queued','running') AND NOT cancel_requested")
                .bind(id).execute(&mut *tx).await?;
            if updated.rows_affected() > 0 {
                audit(&mut tx, actor, "jobs.cancel_requested", &id.to_string()).await?;
                super::runtime::claims::notify(&mut tx, id).await?;
            }
            tx.commit().await?;
            Ok(crate::ops::responses::ok())
        }
        _ => Err(Error::missing("Unknown job operation.")),
    }
}
