use super::{
    audit, lock_queue, object,
    page::{self, Cursor, Field, Kind, Sort},
};
use crate::Error;
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, QueryBuilder};
use std::{
    sync::Mutex,
    time::{Duration, Instant},
};
use tokio::sync::{Semaphore, SemaphorePermit};
use uuid::Uuid;

// Shared by dashboard and automation requests. Leave the other connections
// available to the queue, workers and application controls.
static HISTORY_READS: Semaphore = Semaphore::const_new(2);

// A connection limit alone would still allow back-to-back expensive searches.
// Share a burst of three seconds of filtered reads per process, replenished
// at 250 ms per second. Short interactive bursts can use either slot.
static HISTORY_BUDGET: Mutex<Option<Instant>> = Mutex::new(None);
struct HistoryRead {
    _permit: SemaphorePermit<'static>,
    start: Instant,
}
impl HistoryRead {
    fn begin() -> Result<Self, Error> {
        let busy = || {
            Error(
                axum::http::StatusCode::TOO_MANY_REQUESTS,
                "Job history is busy. Try again shortly.".into(),
            )
        };
        let permit = HISTORY_READS.try_acquire().map_err(|_| busy())?;
        let start = Instant::now();
        if HISTORY_BUDGET
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .is_some_and(|until| until > start + Duration::from_secs(12))
        {
            return Err(busy());
        }
        Ok(Self {
            _permit: permit,
            start,
        })
    }
}
impl Drop for HistoryRead {
    fn drop(&mut self) {
        let mut debt = HISTORY_BUDGET.lock().unwrap_or_else(|p| p.into_inner());
        let now = Instant::now();
        let elapsed = now.duration_since(self.start).min(Duration::from_secs(3));
        *debt = Some(debt.unwrap_or(now).max(now) + elapsed * 4);
    }
}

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

// Read one extra ID to distinguish a complete sparse result from a
// frequent term. The lateral equality probe can stop as soon as it has
// enough matches. Keep the sort, filters and cursor on the same snapshot.
const SPARSE: usize = 512;
async fn matching_ids(
    tx: &mut sqlx::PgConnection,
    search: &str,
    action: Option<&str>,
) -> Result<Vec<Uuid>, Error> {
    let sql=concat!("SELECT hit.id FROM (",include_str!("job_names.sql"),
         "$1)) > 0 AND ($2::text IS NULL OR action=$2)) n
        CROSS JOIN LATERAL (
            SELECT id FROM job_runs j WHERE (j.label,j.action,j.requested_by)=(n.label,n.action,n.requested_by)
            LIMIT $3
        ) hit LIMIT $3");
    Ok(sqlx::query_scalar(sql)
        .bind(search)
        .bind(action)
        .bind(SPARSE as i32 + 1)
        .fetch_all(tx)
        .await?)
}

async fn list(pool: &PgPool, req: JobList) -> Result<Value, Error> {
    let n = page::limit(req.limit)?;
    let sort = req.sort.unwrap_or_else(|| Sort::descending("time"));
    let by = field(&sort.id)?;
    if req
        .action
        .as_ref()
        .is_some_and(|action| action.is_empty() || action.encode_utf16().count() > 80)
    {
        return Err(Error::bad("Invalid job action."));
    }
    let search = req.search.as_deref().unwrap_or_default();
    if search.chars().count() > 120 || search.contains('\0') {
        return Err(Error::bad("Invalid job search."));
    }
    let search = search.trim();
    let filtered = !search.is_empty() || req.view.as_deref() == Some("warnings");
    let _read = filtered.then(HistoryRead::begin).transpose()?;
    let mut transaction = if filtered {
        let mut tx = pool.begin().await?;
        sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
            .execute(&mut *tx)
            .await?;
        sqlx::query("SET LOCAL statement_timeout = '1500ms'")
            .execute(&mut *tx)
            .await?;
        Some(tx)
    } else {
        None
    };
    let mut q = QueryBuilder::new("");
    let mut sparse = None;
    if let Some(tx) = transaction.as_mut()
        && !search.is_empty()
    {
        let ids = matching_ids(tx, search, req.action.as_deref()).await?;
        if ids.len() <= SPARSE {
            sparse = Some(ids);
        } else {
            q.push("WITH matched AS MATERIALIZED (")
                .push(include_str!("job_names.sql"))
                .push_bind(search.to_owned())
                .push("))>0) ");
        }
    }
    q.push(page::SELECT)
        .push(COLS)
        .push(",")
        .push(MESSAGE)
        .push(" AS message,")
        .push(by.sql)
        .push(" AS __key FROM ");
    if let Some(ids) = sparse {
        // A short last page must not walk the time index to exhaustion.
        q.push("(SELECT * FROM job_runs WHERE id=ANY(")
            .push_bind(ids)
            .push(") OFFSET 0) job_runs WHERE true");
    } else if !search.is_empty() {
        // IS TRUE keeps membership as a hashable subplan. A nested loop can
        // otherwise compare each newer run with every retired job identity.
        q.push("job_runs WHERE ((label,action,requested_by) IN (SELECT label,action,requested_by FROM matched)) IS TRUE");
        if matches!(sort.id.as_str(), "job" | "actor") {
            // Both sort keys are available in the dictionary. Seek straight
            // to their index ranges and still require the full identity above.
            q.push(" AND ")
                .push(by.sql)
                .push(" = ANY(ARRAY(SELECT DISTINCT ")
                .push(by.sql)
                .push(" FROM matched))");
        }
    } else {
        q.push("job_runs WHERE true");
    }
    if let Some(action) = req.action {
        q.push(" AND action=").push_bind(action);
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
    let (runs, next) = if let Some(mut tx) = transaction {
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
                                | "restart-check"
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

async fn detail(pool: &PgPool, owner: &str, req: Detail) -> Result<Value, Error> {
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
    let mut response = json!({"run":run,"events":events,"nextCursor":next});
    // A job can be visible to other operators or machine accounts. Only the
    // person who owns the conversation may follow the link back to its run.
    if !crate::is_external() && let Some(id)=sqlx::query_scalar::<_,Uuid>(
        "SELECT r.id FROM mira_dashboard_calls d
        JOIN mira_tool_receipts t ON t.id=d.receipt_id
        JOIN mira_runs r ON r.id=t.run_id AND r.owner=$1
        JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        JOIN job_runs j ON j.id=$2 AND (
            (d.id<>t.id AND j.requested_by='automation:'||d.account_id::text)
            OR (d.id=t.id AND t.tool='mira_dashboard_request' AND t.state='approved'
                AND j.requested_by='human:'||r.owner))
        WHERE d.job_ids <> '{}' AND d.job_ids @> ARRAY[$2::uuid] AND d.state='completed'
        ORDER BY d.id LIMIT 1"
    ).bind(owner).bind(req.id).fetch_optional(pool).await? {
        response["agentRun"]=json!(id);
    }
    Ok(response)
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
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
        "ops_jobs_detail" => detail(pool, owner, serde_json::from_value(input)?).await,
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
