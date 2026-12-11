use super::conversations::output::{Receipt, RunActivity, RunState};
use super::*;
use crate::ops::page::{self, Cursor, Direction, Field, Kind, Sort};
use serde::Serialize;
use sqlx::{Postgres, QueryBuilder, Row};

const READ: &str = "mira:runs:read";
pub(super) const OPS: &[Operation] = &[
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
    sort_cursor: Option<Cursor>,
    // Older dashboard bundles send this field on every history request.
    #[serde(default, rename = "needsReview")]
    #[schemars(skip)]
    _legacy_filter: bool,
    // Accepted by existing dashboard clients using the common page schema.
    #[serde(default, rename = "archived")]
    _archived: bool,
    before: Option<Uuid>,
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
    state: RunState,
    cancel_requested: bool,
    #[serde(
        default,
        deserialize_with = "super::conversations::output::outcome_message"
    )]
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
        r.task_id AS "taskId",r.state,r.cancel_requested AS "cancelRequested",r.message,r.created_at::text AS "createdAt",
        r.started_at::text AS "startedAt",r.finished_at::text AS "finishedAt",
        a.title AS "automationName",c.id IS NOT NULL AS "conversationAvailable" "#};
}
macro_rules! project {
    () => {
        concat!(
            columns!(),
            ",COALESCE(c.title,'Deleted conversation') AS title "
        )
    };
}
macro_rules! joins {
    ()=>{" FROM mira_runs r LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
        LEFT JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner AND a.deleted_at IS NULL WHERE r.owner="};
}
/// The conversation titles a runs list shows: all of them to the operator, and to a Mira
/// run only those of the conversations it may read.
enum Titles {
    All,
    Readable {
        /// The run's own conversation.
        chat: Uuid,
        /// The run may read the operator's conversations and search their history, so it
        /// reads the title of each conversation that search reaches.
        history: bool,
    },
}
impl Titles {
    /// The caller's titles. The principal of a Mira run's call was read again for this
    /// call, its dashboard grants included, so a grant or history withdrawn since the run
    /// started already counts. Any other caller, the operator's dashboard or an
    /// automation client, reads every title as before.
    fn of_caller() -> Self {
        match super::active_run() {
            Ok(run) => Self::Readable {
                chat: run.chat(),
                history: run.has_grant("mira:conversations:read")
                    && run.allows("mira_history_search"),
            },
            Err(_) => Self::All,
        }
    }
    /// The title column: `Conversation` in place of a title the caller may not read, so
    /// neither the search nor the sort by conversation reaches it.
    fn push(&self, query: &mut QueryBuilder<Postgres>) {
        match *self {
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
        .push(columns!())
        .push(",");
    titles.push(&mut query);
    query
        .push(" AS title,r.created_at AS sort_time")
        .push(joins!())
        .push_bind(owner);
    if let Some(before) = req.before {
        query.push(" AND r.id<").push_bind(before);
    }
    query.push(") history WHERE true");
    // On the title the caller reads, not the conversation's own.
    if !search.is_empty() {
        query.push(" AND strpos(lower(title||' '||coalesce(\"automationName\",'')||' '||state),lower(").push_bind(search).push("))>0");
    }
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
                "SELECT to_jsonb(s) FROM (SELECT CASE WHEN c.id IS NOT NULL THEN r.activity END AS activity,
                    r.effective_settings->>'model' AS model,
                    coalesce(r.effective_settings->'unavailable','[]'::jsonb) AS unavailable,",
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
                FROM mira_tool_receipts t JOIN mira_runs r ON r.id=t.run_id
                JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner AND c.deleted_at IS NULL
                WHERE r.owner=$1 AND r.id=$2 AND ($3::uuid IS NULL OR t.id<$3)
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
