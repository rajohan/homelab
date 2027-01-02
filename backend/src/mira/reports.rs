use super::*;
use chrono::{DateTime, Utc};

const READ: &str = "mira:reports:read";
const WRITE: &str = "mira:reports:write";
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>(
        "mira_reports_list",
        "Search the owner's reports by source, date, kind or outcome.",
        READ,
    ),
    Operation::new::<Record>(
        "mira_reports_read",
        "Read a saved report or its deletion marker.",
        READ,
    ),
    Operation::new::<Create>(
        "mira_reports_create",
        "Publish a report, optionally linked to an owned task.",
        WRITE,
    ),
    Operation::new::<Change>(
        "mira_reports_change",
        "Archive, restore or delete a report at a known version.",
        WRITE,
    ),
];

stored_enum!(Kind { Brief => "brief", Summary => "summary", Improvement => "improvement", Task => "task", Other => "other" });
stored_enum!(Source { Manual => "manual", Chat => "chat", Automation => "automation" });
stored_enum!(Outcome { Queued => "queued", Running => "running", Completed => "completed", Interrupted => "interrupted", Failed => "failed", NeedsAttention => "needs_attention" });
stored_enum!(Action { Archive => "archive", Restore => "restore", Delete => "delete" });

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(deny_unknown_fields)]
pub(super) struct Report {
    id: Uuid,
    title: String,
    kind: String,
    markdown: String,
    task_id: Option<Uuid>,
    /// The original task is unavailable. Use the report without looking up its task.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    task_unavailable: bool,
    run_id: Option<Uuid>,
    version: i32,
    archived_at: Option<String>,
    created_at: String,
    automation_id: Option<Uuid>,
    conversation_id: Option<Uuid>,
    outcome: Option<Outcome>,
    source: Source,
}

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[schemars(deny_unknown_fields)]
pub(super) struct Detail {
    #[serde(flatten)]
    report: Report,
    deleted: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    #[serde(default)]
    archived: bool,
    /// Include only reports from failed or interrupted runs and runs needing attention.
    #[serde(default)]
    issues: bool,
    kind: Option<Kind>,
    source: Option<Source>,
    outcome: Option<Outcome>,
    from: Option<DateTime<Utc>>,
    until: Option<DateTime<Utc>>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Create {
    #[schemars(length(min = 1, max = 160))]
    title: String,
    kind: Kind,
    #[schemars(length(min = 1, max = 32000))]
    markdown: String,
    task_id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Change {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    action: Action,
}

macro_rules! report_query {
    ($extra:literal, $filter:literal) => { concat!(
        r#"SELECT to_jsonb(reports) FROM (
        SELECT p.id,p.title,p.kind,p.markdown,t.id AS "taskId",p.run_id AS "runId",
            p.task_id IS NOT NULL AND t.id IS NULL AS "taskUnavailable",
            p.version,p.archived_at::text AS "archivedAt",p.created_at::text AS "createdAt",
            r.automation_id AS "automationId",c.id AS "conversationId",r.state AS outcome,
            CASE WHEN r.automation_id IS NOT NULL THEN 'automation'
                WHEN r.id IS NOT NULL THEN 'chat' ELSE 'manual' END AS source "#,
        $extra,
        " FROM mira_reports p LEFT JOIN mira_runs r ON r.id=p.run_id AND r.owner=p.owner
          LEFT JOIN mira_tasks t ON t.id=p.task_id AND t.owner=p.owner AND t.deleted_at IS NULL
          LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=p.owner AND c.deleted_at IS NULL
          WHERE p.owner=$1 ",$filter,") reports"
    ) };
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    // Reports from this or earlier Memory runs can contain personal details.
    let isolated = super::active_run().is_ok_and(|run| run.reviewing_knowledge());
    match op {
        "mira_reports_list" => {
            let q: List = serde_json::from_value(input)?;
            let rows=sqlx::query_scalar::<_,sqlx::types::Json<Report>>(report_query!("","
                AND p.deleted_at IS NULL AND (p.archived_at IS NOT NULL)=$2
                AND ($3::uuid IS NULL OR p.id<$3)
                AND ($4::text='' OR strpos(lower(p.title || ' ' || p.markdown || ' ' || p.kind),lower($4))>0)
                AND ($5::text IS NULL OR p.kind=$5) AND ($6::text IS NULL OR r.state=$6)
                AND ($7::text IS NULL OR (CASE WHEN r.automation_id IS NOT NULL THEN 'automation' WHEN r.id IS NOT NULL THEN 'chat' ELSE 'manual' END)=$7)
                AND ($8::timestamptz IS NULL OR p.created_at >= $8)
                AND ($9::timestamptz IS NULL OR p.created_at < $9)
                AND (NOT $10 OR r.state IN ('failed','interrupted','needs_attention'))
                AND (NOT $11 OR r.automation_kind IS DISTINCT FROM 'memory')
                ORDER BY p.id DESC LIMIT 31"))
                .bind(owner).bind(q.archived).bind(q.before).bind(bounded(&q.search,0,160)?)
                .bind(q.kind.as_ref().map(Kind::value)).bind(q.outcome.as_ref().map(Outcome::value))
                .bind(q.source.as_ref().map(Source::value)).bind(q.from).bind(q.until).bind(q.issues).bind(isolated).fetch_all(pool).await?;
            Ok(output::Page::from_rows(rows, 30, |r| r.id))
        }
        "mira_reports_read" => {
            let q: Record = serde_json::from_value(input)?;
            sqlx::query_scalar::<_, sqlx::types::Json<Detail>>(report_query!(
                ",p.deleted_at IS NOT NULL AS deleted",
                "AND p.id=$2 AND (NOT $3 OR r.automation_kind IS DISTINCT FROM 'memory')"
            ))
            .bind(owner)
            .bind(q.id)
            .bind(isolated)
            .fetch_optional(pool)
            .await?
            .map(|row| json!(row.0))
            .ok_or_else(|| Error::missing("Report not found."))
        }
        "mira_reports_create" => {
            let mut tx = pool.begin().await?;
            let result = create_in(&mut tx, owner, input, None).await?;
            tx.commit().await?;
            Ok(result)
        }
        "mira_reports_change" => {
            let q: Change = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            change_in(&mut tx, owner, q).await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown report operation.")),
    }
}

pub(super) async fn delete_in(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    target: Versioned,
) -> Result<(), Error> {
    change_in(
        tx,
        owner,
        Change {
            id: target.id,
            version: target.version,
            action: Action::Delete,
        },
    )
    .await
}

async fn change_in(tx: &mut turns::Tx<'_>, owner: &str, q: Change) -> Result<(), Error> {
    let action = q.action.value();
    let changed=sqlx::query("UPDATE mira_reports SET archived_at=CASE WHEN $4='archive' THEN now() END,
            deleted_at=CASE WHEN $4='delete' THEN now() END,markdown=CASE WHEN $4='delete' THEN '' ELSE markdown END,
            title=CASE WHEN $4='delete' THEN 'Deleted report' ELSE title END,version=version+1
            WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL")
            .bind(q.id).bind(owner).bind(q.version).bind(action).execute(&mut **tx).await?;
    require_changed(changed.rows_affected())?;
    crate::event(tx, owner, &format!("report.{action}"), &q.id.to_string()).await?;
    Ok(())
}

pub(super) async fn create_in(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    input: Value,
    run: Option<Uuid>,
) -> Result<Value, Error> {
    create_as(tx, owner, input, run, &crate::actor(owner)).await
}

pub(in crate::mira) async fn create_as(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    input: Value,
    run: Option<Uuid>,
    actor: &str,
) -> Result<Value, Error> {
    let q: Create = serde_json::from_value(input)?;
    if let Some(task) = q.task_id {
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_tasks WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR SHARE")
            .bind(task).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(|| Error::missing("Task not found."))?;
    }
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO mira_reports(id,owner,title,kind,markdown,task_id,run_id) VALUES($1,$2,$3,$4,$5,$6,$7)")
        .bind(id).bind(owner).bind(bounded(&q.title,1,160)?).bind(q.kind.value())
        .bind(bounded(&q.markdown,1,32000)?).bind(q.task_id).bind(run).execute(&mut **tx).await?;
    crate::event_as(tx, owner, actor, "report.created", &id.to_string()).await?;
    Ok(json!(Record { id }))
}
