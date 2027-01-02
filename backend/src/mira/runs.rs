pub(super) mod usage;

use super::conversations::output::{Receipt, RunActivity, RunState};
use super::*;
use crate::ops::page::{self, Cursor, Field, Kind, Sort};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder};

const READ: &str = "mira:runs:read";
pub(super) const OPS: &[Operation] = &[
    Operation::operator::<usage::Window>(
        "mira_runs_usage",
        "Summarize the operator's recorded agent and model usage.",
    ),
    Operation::new::<List>("mira_runs_list", "List and sort run history.", READ),
    Operation::new::<Read>(
        "mira_runs_read",
        "Read a run and a bounded page of its tool receipts.",
        READ,
    ),
    Operation::operator::<Record>(
        "mira_runs_cancel",
        "Stop an owned queued or active run.",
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
    cursor: Option<Cursor>,
    /// Filter before sorting and paging, so long-running turns stay visible.
    #[serde(default)]
    active_only: bool,
    /// Only runs started by an automation, including one-off manual invocations.
    #[serde(default)]
    automations_only: bool,
    /// Restrict to one automation, even if its title changed.
    automation_id: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub(super) struct Summary {
    id: Uuid,
    conversation_id: Uuid,
    automation_id: Option<Uuid>,
    task_id: Option<Uuid>,
    /// This was task work, but the task and its progress are no longer available.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    task_unavailable: bool,
    state: RunState,
    cancel_requested: bool,
    message: Option<String>,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    title: String,
    automation_name: Option<String>,
    agent: Option<String>,
    conversation_available: bool,
    /// Current public step, only on the operator's active runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    current_step: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
struct RunDetails {
    #[serde(flatten)]
    summary: Summary,
    activity: Option<RunActivity>,
    /// The model the run is on, or ran on, once it started.
    model: Option<String>,
    /// The models that could not run the work before it moved to `model`, in the order
    /// they were tried.
    unavailable: Vec<Skipped>,
}

/// A model that could not run the work, and why.
#[derive(Serialize, Deserialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(in crate::mira) struct Skipped {
    model: String,
    /// The name people see.
    name: String,
    reason: super::runtime::Unavailable,
}

#[derive(Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct Details {
    run: RunDetails,
    #[serde(flatten)]
    receipts: output::Page<Receipt>,
    /// Dashboard requests on this page, available only to the signed-in owner.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    dashboard: Vec<DashboardCall>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct DashboardCall {
    receipt: Uuid,
    account: String,
    operation: String,
    state: String,
    jobs: Vec<Uuid>,
}

async fn dashboard_calls(
    pool: &PgPool,
    owner: &str,
    page: &output::Page<Receipt>,
) -> Result<Vec<DashboardCall>, Error> {
    if crate::is_external() || page.rows.is_empty() {
        return Ok(Vec::new());
    }
    let receipts: Vec<_> = page.rows.iter().map(|row| row.id).collect();
    let calls=sqlx::query_scalar::<_,sqlx::types::Json<DashboardCall>>(
        "SELECT to_jsonb(x) FROM (
            SELECT d.receipt_id AS receipt,
                CASE WHEN d.id=t.id AND t.tool='mira_dashboard_request' THEN 'Operator approval'
                    ELSE coalesce(a.label,'Mira access') END AS account,d.operation,
                CASE WHEN d.state='issued' AND d.expires_at<=clock_timestamp() THEN 'expired'
                     ELSE d.state END AS state,d.job_ids AS jobs
            FROM mira_dashboard_calls d JOIN mira_tool_receipts t ON t.id=d.receipt_id
            JOIN mira_runs r ON r.id=t.run_id
            JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
            LEFT JOIN automation_accounts a ON a.id=d.account_id
            WHERE d.receipt_id=ANY($1) AND r.owner=$2 ORDER BY d.id LIMIT 64
        ) x"
    ).bind(&receipts).bind(owner).fetch_all(pool).await?;
    Ok(calls.into_iter().map(|row| row.0).collect())
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub(super) struct TaskHistory {
    pub version: i32,
    pub conversation_id: Option<Uuid>,
    #[serde(flatten)]
    pub runs: output::Page<Summary>,
}
/// A summary's columns but its title.
macro_rules! columns {
    () => {r#"r.id,r.conversation_id AS "conversationId",r.automation_id AS "automationId",
        t.id AS "taskId",r.task_id IS NOT NULL AND t.id IS NULL AS "taskUnavailable",
        r.state,r.cancel_requested AS "cancelRequested",r.message,r.created_at::text AS "createdAt",
        r.started_at::text AS "startedAt",r.finished_at::text AS "finishedAt",
        a.title AS "automationName",c.id IS NOT NULL AS "conversationAvailable" "#};
}
// Never attribute a deleted specialist's work to the default assistant.
macro_rules! agent_name {
    () => { $crate::mira::run_agent_name!("'Mira'") };
    ($default:literal) => {concat!(r#"CASE WHEN c.id IS NULL OR r.id IS NULL THEN NULL
        WHEN r.settings->>'agent' IS NOT NULL THEN coalesce(
            (SELECT g.name FROM mira_agents g WHERE g.owner=r.owner AND g.id::text=r.settings->>'agent'), 'Former specialist')
        WHEN c.parent_run_id IS NOT NULL THEN 'Helper'
        ELSE "#,$default," END AS agent ")};
}
pub(crate) use agent_name;
macro_rules! project {
    ($read:literal) => {
        concat!(
            columns!(),
            ",",
            agent_name!(),
            ",CASE WHEN ", $read, " THEN COALESCE(c.title,'Deleted conversation') ELSE 'Conversation' END AS title "
        )
    };
}
macro_rules! joins {
    ()=>{" FROM mira_runs r LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner AND t.deleted_at IS NULL
        LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL WHERE r.owner="};
}
/// Run status alone does not confer access to conversation titles.
enum Titles {
    All,
    Hidden,
    Readable {
        /// The run's own conversation.
        chat: Uuid,
        /// The run may read the operator's conversations and search their history, so it
        /// reads the title of each conversation that search reaches.
        history: bool,
    },
}
impl Titles {
    /// The caller's current grants also constrain search and sorting.
    fn of_caller() -> Self {
        match super::active_run() {
            Ok(run) => Self::Readable {
                chat: run.chat(),
                history: run.reads_other_titles(),
            },
            Err(_) if crate::has_grant("mira:conversations:read") => Self::All,
            Err(_) => Self::Hidden,
        }
    }
    /// The title column: `Conversation` in place of a title the caller may not read, so
    /// neither the search nor the sort by conversation reaches it.
    fn push(&self, query: &mut QueryBuilder<Postgres>) {
        match *self {
            Self::Hidden => {
                query.push("'Conversation'::text");
            }
            Self::All => {
                query.push("COALESCE(c.title,'Deleted conversation')");
            }
            Self::Readable { chat, history } => {
                query
                    .push("CASE WHEN c.id IS NULL THEN 'Deleted conversation' WHEN c.id=")
                    .push_bind(chat);
                // The conversations mira_history_search reaches.
                if history {
                    query.push(" OR (c.parent_run_id IS NULL AND c.archived_at IS NULL AND c.settings->>'useHistory' IS DISTINCT FROM 'false')");
                }
                query.push(" THEN c.title ELSE 'Conversation' END");
            }
        }
    }
}

async fn list(
    pool: &PgPool,
    owner: &str,
    titles: Titles,
    req: List,
) -> Result<Value, Error> {
    let search = bounded(&req.search, 0, 160)?;
    let sort = req.sort.unwrap_or_else(|| Sort::descending("time"));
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
    let mut query = page::query();
    query
        .push("history.*,")
        .push(key)
        .push(" AS __key FROM (SELECT ")
        .push(columns!())
        .push(",");
    query
        .push(match titles {
            Titles::All | Titles::Hidden => agent_name!(),
            Titles::Readable { .. } => "NULL::text AS agent",
        })
        .push(",");
    if req.active_only && matches!(titles, Titles::All) && !crate::is_machine() {
        query.push(r#"CASE WHEN c.id IS NOT NULL AND r.state='running' AND NOT r.cancel_requested
            THEN coalesce((SELECT concat(f.details->'trace'->>'name',' · ',
                f.details->'trace'->'steps'->((f.details->'trace'->>'current')::integer)->>'agent',
                CASE WHEN f.state='reviewing' THEN ' reviewing' ELSE ' working' END)
              FROM mira_flow_runs f WHERE f.parent_run_id=r.id AND f.owner=r.owner
              AND f.state IN ('working','reviewing') ORDER BY f.updated_at DESC,f.id DESC LIMIT 1),
              jsonb_path_query_first(r.activity,'$.plan[*] ? (@.status == "inProgress")')->>'step')
            END AS "currentStep","#);
    }
    titles.push(&mut query);
    query
        .push(" AS title,r.created_at AS sort_time")
        .push(joins!())
        .push_bind(owner);
    if req.active_only {
        query.push(" AND r.state IN ('queued','running')");
    }
    if let Some(automation) = req.automation_id {
        query.push(" AND r.automation_id=").push_bind(automation);
    } else if req.automations_only {
        query.push(" AND r.automation_id IS NOT NULL");
    }
    query.push(") history WHERE true");
    // On the title the caller reads, not the conversation's own.
    if !search.is_empty() {
        query.push(" AND strpos(lower(title||' '||coalesce(\"automationName\",'')||' '||state),lower(").push_bind(search).push("))>0");
    }
    let (rows, next_cursor) =
        page::fetch::<Summary>(pool, query, field, sort, req.cursor.as_ref(), 30).await?;
    Ok(json!(output::Page { rows, next_cursor }))
}

pub(super) async fn task_page(
    tx: &mut super::turns::Tx<'_>,
    owner: &str,
    task: Uuid,
    before: Option<Uuid>,
) -> Result<output::Page<Summary>, Error> {
    let rows=sqlx::query_scalar::<_,sqlx::types::Json<Summary>>(concat!("SELECT to_jsonb(s) FROM (SELECT ",project!("$4"),joins!(),"$1 AND r.task_id=$2 AND ($3::uuid IS NULL OR r.id<$3) ORDER BY r.id DESC LIMIT 31) s"))
        .bind(owner).bind(task).bind(before).bind(crate::has_grant("mira:conversations:read")).fetch_all(&mut **tx).await?;
    Ok(output::Page::with_cursor(rows, 30, |row| row.id))
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_runs_usage" => usage::read(pool, owner, input).await,
        "mira_runs_list" => {
            list(
                pool,
                owner,
                Titles::of_caller(),
                serde_json::from_value(input)?,
            )
            .await
        }
        "mira_runs_read" => {
            let q: Read = serde_json::from_value(input)?;
            let run = sqlx::query_scalar::<_, sqlx::types::Json<RunDetails>>(concat!(
                // A deleted conversation's run stays listed without what it did.
                "SELECT to_jsonb(s) FROM (SELECT CASE WHEN c.id IS NOT NULL AND $4 THEN r.activity END AS activity,
                    r.effective_settings->>'model' AS model,
                    coalesce(r.effective_settings->'unavailable','[]'::jsonb) AS unavailable,",
                project!("$3"),
                joins!(),
                "$1 AND r.id=$2) s"
            ))
            .bind(owner)
            .bind(q.id)
            .bind(crate::has_grant("mira:conversations:read"))
            .bind(crate::has_grant("mira:activity:read") && crate::has_grant("mira:conversations:read"))
            .fetch_optional(pool)
            .await?
            .ok_or_else(|| Error::missing("Run not found."))?;
            let rows = sqlx::query_scalar::<_, sqlx::types::Json<Receipt>>(concat!(
                include_str!("receipts.sql"),
                r#" SELECT to_jsonb(x) FROM (
                SELECT id, tool, state, CASE WHEN $4 THEN message END AS message, job_status AS "jobStatus",
                    created_at::text AS "createdAt",finished_at::text AS "finishedAt"
                FROM receipts WHERE run_id=$2 AND ($3::uuid IS NULL OR id<$3)
                ORDER BY id DESC LIMIT 33) x"#
            ))
            .bind(owner)
            .bind(q.id)
            .bind(q.before)
            .bind(crate::has_grant("mira:activity:read") && crate::has_grant("mira:conversations:read"))
            .fetch_all(pool)
            .await?;
            let receipts = output::Page::with_cursor(rows, 32, |r| r.id);
            Ok(json!(Details {
                run: run.0,
                dashboard: dashboard_calls(pool, owner, &receipts).await?,
                receipts,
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
                // Some pending inputs can still point at an earlier turn in this chat.
                sqlx::query("WITH stopped AS (
                    UPDATE mira_chat_inputs i SET state='stopped',lease_token=NULL FROM mira_runs r
                    WHERE r.id=$1 AND r.owner=$2 AND i.conversation_id=r.conversation_id AND i.owner=r.owner
                    AND i.state IN ('pending','sending') RETURNING i.id
                ) UPDATE mira_messages m SET state='interrupted' FROM stopped s WHERE m.id=s.id AND m.state='queued'")
                    .bind(q.id).bind(owner).execute(&mut *tx).await?;
                sqlx::query(
                    "UPDATE mira_addressees q SET state='stopped' FROM mira_runs r WHERE r.id=$1 AND r.owner=$2
                         AND q.conversation_id=r.conversation_id AND q.owner=r.owner AND q.state='pending'",
                )
                .bind(q.id)
                .bind(owner)
                .execute(&mut *tx)
                .await?;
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
        _ => Err(Error::missing("Unknown run operation.")),
    }
}
