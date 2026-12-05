use super::conversations::output::{Receipt, RunActivity, RunState};
use super::*;
use crate::ops::page::{self, Cursor, Direction, Field, Kind, Sort};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder, Row};

const READ: &str = "mira:runs:read";
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>(
        "mira_runs_list",
        "Sort run history or list unresolved runs.",
        READ,
    ),
    Operation::new::<Read>(
        "mira_runs_read",
        "Read a run and a bounded page of its tool receipts.",
        READ,
    ),
    Operation::operator::<Record>(
        "mira_runs_cancel",
        "Stop an owned queued or active run.",
    ),
    Operation::operator::<Resolve>(
        "mira_runs_resolve",
        "Record the operator's review of a terminal run.",
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Read {
    id: Uuid,
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct List {
    sort: Option<Sort>,
    sort_cursor: Option<Cursor>,
    #[serde(default)]
    needs_review: bool,
    // Accepted by existing dashboard clients using the common page schema.
    #[serde(default, rename = "archived")]
    _archived: bool,
    before: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Reviewed,
    Dismissed,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Resolution {
    outcome: Outcome,
    reason: String,
    closed_at: String,
    closed_by: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub(super) struct Summary {
    id: Uuid,
    followup_resolution: Option<Resolution>,
    conversation_id: Uuid,
    automation_id: Option<Uuid>,
    task_id: Option<Uuid>,
    state: RunState,
    cancel_requested: bool,
    message: Option<String>,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    title: String,
    automation_name: Option<String>,
    conversation_available: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Next<'a> {
    id: Uuid,
    sort: &'a Sort,
    value: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
struct RunDetails {
    #[serde(flatten)]
    summary: Summary,
    needs_followup: bool,
    activity: Option<RunActivity>,
}

#[derive(Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct Details {
    run: RunDetails,
    #[serde(flatten)]
    receipts: output::Page<Receipt>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub(super) struct TaskHistory {
    pub version: i32,
    pub conversation_id: Option<Uuid>,
    pub review_run_id: Option<Uuid>,
    #[serde(flatten)]
    pub runs: output::Page<Summary>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Resolve {
    id: Uuid,
    outcome: Outcome,
    #[schemars(length(min = 4, max = 2000))]
    reason: String,
}

macro_rules! project {
    () => {r#"r.followup_resolution AS "followupResolution",r.id,r.conversation_id AS "conversationId",r.automation_id AS "automationId",
        r.task_id AS "taskId",r.state,r.cancel_requested AS "cancelRequested",r.message,r.created_at::text AS "createdAt",
        r.started_at::text AS "startedAt",r.finished_at::text AS "finishedAt",COALESCE(c.title,'Deleted conversation') AS title,
        a.title AS "automationName",c.id IS NOT NULL AS "conversationAvailable" "#};
}
macro_rules! joins {
    ()=>{" FROM mira_runs r LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL WHERE r.owner="};
}
macro_rules! review {
    ()=>{"(r.state NOT IN ('queued','running') AND (r.state IN ('failed','needs_attention') OR (r.state='interrupted' AND NOT r.cancel_requested)
        OR EXISTS(SELECT 1 FROM mira_tool_receipts t WHERE t.run_id=r.id AND t.state='unknown')))"};
}
async fn list(pool: &PgPool, owner: &str, req: List) -> Result<Value, Error> {
    let search = bounded(&req.search, 0, 160)?;
    let sort = req.sort.unwrap_or(Sort {
        id: "time".into(),
        direction: Direction::Descending,
    });
    let (key, kind) = match sort.id.as_str() {
        "conversation" => ("lower(title)", Kind::Text),
        "state" => ("state", Kind::Text),
        "time" => ("sort_time", Kind::Timestamp),
        _ => return Err(Error::bad("Unknown run sort column.")),
    };
    let field = Field {
        sql: key,
        kind,
        nullable: false,
    };
    let mut query = QueryBuilder::<Postgres>::new(
        "SELECT to_jsonb(page)-'sort_time'-'cursor_value' AS data,to_jsonb(page.cursor_value) AS key FROM (SELECT history.*,",
    );
    query
        .push(key)
        .push(" AS cursor_value FROM (SELECT ")
        .push(project!())
        .push(",r.created_at AS sort_time")
        .push(joins!())
        .push_bind(owner);
    if req.needs_review {
        query
            .push(" AND r.followup_resolution IS NULL AND ")
            .push(review!());
    }
    if let Some(before) = req.before {
        query.push(" AND r.id<").push_bind(before);
    }
    if !search.is_empty() {
        query.push(" AND strpos(lower(coalesce(c.title,'Deleted conversation')||' '||coalesce(a.title,'')||' '||r.state),lower(").push_bind(search).push("))>0");
    }
    query.push(") history WHERE true");
    page::seek(&mut query, &sort, req.sort_cursor.as_ref(), &field)?;
    page::order(&mut query, &sort, &field);
    query
        .push(" LIMIT 31) page ORDER BY cursor_value ")
        .push(sort.direction.sql())
        .push(",id ")
        .push(sort.direction.sql());
    let fetched = query.build().fetch_all(pool).await?;
    let mut rows = Vec::new();
    let mut next = None;
    for row in fetched.iter().take(30) {
        let sqlx::types::Json(data): sqlx::types::Json<Summary> = row.try_get("data")?;
        if rows.len() == 29 && fetched.len() > 30 {
            let sqlx::types::Json(key) = row.try_get("key")?;
            next = Some(Next {
                id: data.id,
                sort: &sort,
                value: key,
            });
        }
        rows.push(data);
    }
    Ok(json!(output::Page {
        rows,
        next_cursor: next
    }))
}

pub(super) async fn task_page(
    tx: &mut super::turns::Tx<'_>,
    owner: &str,
    task: Uuid,
    before: Option<Uuid>,
) -> Result<output::Page<Summary>, Error> {
    let rows=sqlx::query_scalar::<_,sqlx::types::Json<Summary>>(concat!("SELECT to_jsonb(s) FROM (SELECT ",project!(),joins!(),"$1 AND r.task_id=$2 AND ($3::uuid IS NULL OR r.id<$3) ORDER BY r.id DESC LIMIT 30) s"))
        .bind(owner).bind(task).bind(before).fetch_all(&mut **tx).await?;
    Ok(output::Page::with_cursor(rows, 30, |row| row.id))
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_runs_list" => list(pool, owner, serde_json::from_value(input)?).await,
        "mira_runs_read" => {
            let q: Read = serde_json::from_value(input)?;
            let run = sqlx::query_scalar::<_, sqlx::types::Json<RunDetails>>(concat!(
                "SELECT to_jsonb(s) FROM (SELECT ",
                review!(),
                r#" AS "needsFollowup",r.activity,"#,
                project!(),
                joins!(),
                "$1 AND r.id=$2) s"
            ))
            .bind(owner)
            .bind(q.id)
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| Error::missing("Run not found."))?;
            let rows=sqlx::query_scalar::<_,sqlx::types::Json<Receipt>>(r#"SELECT to_jsonb(x) FROM (SELECT t.id,t.tool,t.state,t.message,t.created_at::text AS "createdAt",t.finished_at::text AS "finishedAt"
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id WHERE r.owner=$1 AND r.id=$2 AND ($3::uuid IS NULL OR t.id<$3)
                ORDER BY t.id DESC LIMIT 32) x"#).bind(owner).bind(q.id).bind(q.before).fetch_all(pool).await?;
            Ok(json!(Details {
                run: run.0,
                receipts: output::Page::with_cursor(rows, 32, |r| r.id)
            }))
        }
        "mira_runs_cancel" => {
            let q: Record = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let (state,assistant)=sqlx::query_as::<_,(String,Uuid)>("SELECT state,assistant_message_id FROM mira_runs WHERE id=$1 AND owner=$2 FOR UPDATE")
                .bind(q.id).bind(owner).fetch_optional(&mut *tx).await?.ok_or_else(||Error::missing("Run not found."))?;
            if matches!(state.as_str(), "queued" | "running") {
                sqlx::query("UPDATE mira_runs SET cancel_requested=true,state=CASE WHEN state='queued' THEN 'interrupted' ELSE state END,
                    finished_at=CASE WHEN state='queued' THEN now() ELSE finished_at END WHERE id=$1 AND owner=$2")
                    .bind(q.id).bind(owner).execute(&mut *tx).await?;
                if state == "queued" {
                    sqlx::query(
                        "UPDATE mira_messages SET state='interrupted' WHERE id=$1",
                    )
                    .bind(assistant)
                    .execute(&mut *tx)
                    .await?;
                }
                crate::event(&mut tx, owner, "run.cancel_requested", &q.id.to_string())
                    .await?;
            }
            tx.commit().await?;
            Ok(Value::Null)
        }
        "mira_runs_resolve" => {
            let q: Resolve = serde_json::from_value(input)?;
            let reason = bounded(&q.reason, 4, 2000)?;
            let outcome = match q.outcome {
                Outcome::Reviewed => "reviewed",
                Outcome::Dismissed => "dismissed",
            };
            let mut tx = pool.begin().await?;
            let (old, eligible) = sqlx::query_as::<_, (Option<Value>, bool)>(concat!(
                "SELECT r.followup_resolution,",
                review!(),
                " FROM mira_runs r WHERE r.id=$1 AND r.owner=$2 FOR UPDATE"
            ))
            .bind(q.id)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or_else(|| Error::missing("Run not found."))?;
            if let Some(resolution) = old {
                if resolution["outcome"] != outcome || resolution["reason"] != reason {
                    return Err(Error::conflict("Follow-up was already closed."));
                }
                tx.commit().await?;
                return Ok(resolution);
            }
            if !eligible {
                return Err(Error::precondition(
                    "This run has no terminal follow-up to close.",
                ));
            }
            let resolution = json!({"outcome":outcome,"reason":reason,"closedAt":chrono::Utc::now().to_rfc3339(),"closedBy":crate::actor(owner)});
            sqlx::query(
                "UPDATE mira_runs SET followup_resolution=$3 WHERE id=$1 AND owner=$2",
            )
            .bind(q.id)
            .bind(owner)
            .bind(&resolution)
            .execute(&mut *tx)
            .await?;
            crate::event(&mut tx, owner, "run.followup_closed", &q.id.to_string())
                .await?;
            tx.commit().await?;
            Ok(resolution)
        }
        _ => Err(Error::missing("Unknown run operation.")),
    }
}
