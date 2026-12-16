use super::{
    audit, lock_queue, object,
    page::{self, Cursor, Field, Kind, Sort},
};
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use tokio::sync::Semaphore;
use uuid::Uuid;

// Shared by dashboard and automation requests. Leave the other connections
// available to the queue, workers and application controls.
static HISTORY_READS: Semaphore = Semaphore::const_new(2);

pub(super) const MESSAGE: &str = include_str!("queue_message.sql");
pub(super) const COLS: &str = r#"id, action,label,resource_class AS "resourceClass",state,attempt,attempt_limit AS "attemptLimit",
        requested_by AS "requestedBy",created_at::text AS "createdAt",started_at::text AS "startedAt",
        finished_at::text AS "finishedAt",cancel_requested AS "cancelRequested",
        job_runs.results @? '$[*].warnings[*]' AS "hasWarnings""#;
/// Keep the worker summary and paginated history on the same completion window.
pub(super) fn failures(q: &mut QueryBuilder<Postgres>, last_day: bool) {
    q.push("state IN ('failed','timed_out')");
    if last_day {
        q.push(" AND finished_at >= now() - interval '24 hours'");
    }
}

const FIELDS: &[&str] = &["job", "state", "size", "attempt", "time", "actor"];

pub(super) fn schema(op: &str) -> Value {
    let id = json!({"type":"string","format":"uuid"});
    match op {
        "ops_jobs_activity" => object(json!({}), &[]),
        "ops_jobs_list" => {
            let mut args = page::params(FIELDS);
            args["action"] = json!({"type":"string","minLength":1,"maxLength":80});
            args["view"] = json!({"enum":["active","queued","running","recent","all","failures","failures24h","warnings"]});
            args["search"] = json!({"type":"string","maxLength":120,"description":"Match the job label, action or requester before pagination."});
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
    sort: Option<Sort>,
    cursor: Option<Cursor>,
    action: Option<String>,
    view: Option<String>,
    search: Option<String>,
}

async fn list(pool: &PgPool, req: JobList) -> Result<Value, Error> {
    let n = page::limit(req.limit)?;
    let sort = req.sort.unwrap_or_else(|| Sort::descending("time"));
    let by = field(&sort.id)?;
    let mut q = page::query();
    q.push(COLS)
        .push(",")
        .push(MESSAGE)
        .push(" AS message,")
        .push(by.sql)
        .push(" AS __key FROM job_runs WHERE true");
    if let Some(action) = req.action {
        if action.is_empty() || action.encode_utf16().count() > 80 {
            return Err(Error::bad("Invalid job action."));
        }
        q.push(" AND action=").push_bind(action);
    }
    let search = req.search.as_deref().unwrap_or_default();
    if search.chars().count() > 120 || search.contains('\0') {
        return Err(Error::bad("Invalid job search."));
    }
    let search = search.trim();
    if !search.is_empty() {
        // A single snapshot and the same literal match for the cheap existence
        // check and the actual page. Common terms can use the requested sort index.
        let matches = |q: &mut QueryBuilder<Postgres>| {
            q.push(" strpos(lower(concat_ws(' ', label, action, replace(requested_by,'human:', 'User: '))), lower(")
                .push_bind(search.to_owned())
                .push("))>0");
        };
        q.push(" AND EXISTS (").push(include_str!("job_names.sql"));
        matches(&mut q);
        matches(q.push(") AND"));
    }
    match req.view.as_deref().unwrap_or("all") {
        "active" => {
            q.push(" AND state IN ('queued','running')");
        }
        state @ ("queued" | "running") => {
            q.push(" AND state=").push_bind(state);
        }
        "warnings" => {
            q.push(" AND state='succeeded' AND job_runs.results @? '$[*].warnings[*]'");
        }
        "recent" => {
            q.push(" AND state NOT IN ('queued','running')");
        }
        "failures" | "failures24h" => {
            failures(q.push(" AND "), req.view.as_deref() == Some("failures24h"));
        }
        "all" => {}
        _ => return Err(Error::bad("Invalid job history view.")),
    }
    let cursor = req.cursor.as_ref();
    let (runs, next) = if !search.is_empty() || req.view.as_deref() == Some("warnings") {
        let _slot = HISTORY_READS.try_acquire().map_err(|_| {
            Error(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Job history is busy. Try again shortly.".into(),
            )
        })?;
        let mut tx = pool.begin().await?;
        sqlx::query("SET LOCAL statement_timeout = '1500ms'")
            .execute(&mut *tx)
            .await?;
        let page = page::fetch::<Value>(&mut *tx, q, by, sort, cursor, n).await?;
        tx.commit().await?;
        page
    } else {
        page::fetch::<Value>(pool, q, by, sort, cursor, n).await?
    };
    Ok(json!({"runs":runs,"nextCursor":next}))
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

pub(super) const RESULT_LIMIT: i32 = 400;

pub(super) fn version_warning(label: &str, reason: &str) -> Value {
    json!({
        "label": label, "operation": "version-check", "warnings": [reason],
        "installed": null, "health": "not-checked", "rebootRequired": null,
    })
}

pub(crate) fn public_results(values: &Value) -> bool {
    values.as_array().is_some_and(|rows| {
        rows.len() <= RESULT_LIMIT as usize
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
                                | "version-check"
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
    let mut events: Vec<Value> = sqlx::query_scalar(
        r#"SELECT to_jsonb(e) FROM (
            SELECT id,actor,action,message,created_at::text AS "createdAt"
            FROM operation_audit WHERE target=$1 AND ($2::uuid IS NULL OR id<$2)
            ORDER BY id DESC LIMIT $3
        ) e ORDER BY e.id DESC"#,
    )
    .bind(req.id.to_string())
    .bind(req.before)
    .bind(n + 1)
    .fetch_all(pool)
    .await?;
    let more = events.len() > n as usize;
    events.truncate(n as usize);
    let next = events.last().filter(|_| more).map(|e| &e["id"]);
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
            // A queued retry's message belongs to its previous attempt in the journal.
            // A running job keeps its progress until the worker confirms the outcome.
            let cancelled = sqlx::query_scalar::<_, bool>(
                "UPDATE job_runs SET cancel_requested=true,
                    state=CASE WHEN state='queued' THEN 'cancelled' ELSE state END,
                    finished_at=CASE WHEN state='queued' THEN now() END,
                    message=CASE WHEN state='running' THEN message END
                 WHERE id=$1 AND state IN ('queued','running') AND NOT cancel_requested
                   AND (action <> 'backups.control' OR state='queued')
                 RETURNING state='cancelled'",
            )
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
            if let Some(cancelled) = cancelled {
                let event = if cancelled {
                    "jobs.cancelled"
                } else {
                    "jobs.cancel_requested"
                };
                audit(&mut tx, actor, event, &id.to_string()).await?;
                super::runtime::claims::notify(&mut tx, id).await?;
            } else if sqlx::query_scalar::<_,bool>(
                "SELECT EXISTS(SELECT FROM job_runs WHERE id=$1 AND action='backups.control' AND state='running')"
            ).bind(id).fetch_one(&mut *tx).await? {
                return Err(Error::conflict("Proxmox is already handling this backup. Wait for the final status."));
            }
            tx.commit().await?;
            Ok(crate::ops::responses::ok())
        }
        _ => Err(Error::missing("Unknown job operation.")),
    }
}
