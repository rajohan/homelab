use super::*;
use chrono::{DateTime, Utc};

const READ: &str = "mira:conversations:read";
const WRITE: &str = "mira:conversations:write";
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>(
        "mira_conversations_list",
        "Search conversations and page through active or archived chats.",
        READ,
    ),
    Operation::new::<Read>(
        "mira_conversations_read",
        "Read a conversation, its messages and latest run.",
        READ,
    ),
    Operation::new::<Create>(
        "mira_conversations_create",
        "Create an empty conversation.",
        WRITE,
    ),
    Operation::new::<Rename>(
        "mira_conversations_rename",
        "Rename a conversation at a known version.",
        WRITE,
    ),
    Operation::new::<super::lifecycle::Change>(
        "mira_conversations_change",
        "Archive, restore or delete a versioned conversation once its work has finished.",
        WRITE,
    ),
];
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Cursor {
    id: Uuid,
    updated_at: DateTime<Utc>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<Cursor>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    #[serde(default)]
    archived: bool,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Read {
    id: Uuid,
    before: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    id: Option<Uuid>,
    #[schemars(length(min = 1, max = 160))]
    title: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Rename {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    #[schemars(length(min = 1, max = 160))]
    title: String,
}

async fn read(pool: &PgPool, owner: &str, q: Read) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ, READ ONLY")
        .execute(&mut *tx)
        .await?;
    let conversation = sqlx::query_scalar::<_, Value>(
        r#"
        SELECT to_jsonb(c) FROM (
            SELECT id,title,version,settings,archived_at::text AS "archivedAt",
                created_at::text AS "createdAt",updated_at::text AS "updatedAt"
            FROM mira_conversations WHERE owner=$1 AND id=$2 AND deleted_at IS NULL
        ) c"#,
    )
    .bind(owner)
    .bind(q.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("Conversation not found."))?;
    let mut messages = sqlx::query_scalar::<_, Value>(include_str!("transcript.sql"))
        .bind(owner)
        .bind(q.id)
        .bind(q.before)
        .fetch_all(&mut *tx)
        .await?;
    messages.reverse();
    let next_cursor = (messages.len() == 50).then(|| &messages[0]["id"]);
    let run=sqlx::query_scalar::<_,Value>(r#"
        SELECT to_jsonb(r) FROM (
            SELECT id,manual,workspace_request AS "workspaceRequest", coalesce(effective_settings->>'model',settings->>'model') AS model,
                coalesce(effective_settings,settings)->>'effort' AS effort,coalesce(effective_settings,settings)->>'serviceTier' AS "serviceTier",
                effective_settings IS NOT NULL AS "settingsResolved",conversation_id AS "conversationId",automation_id AS "automationId",
                task_id AS "taskId",activity,state,cancel_requested AS "cancelRequested",message,created_at::text AS "createdAt",
                started_at::text AS "startedAt",finished_at::text AS "finishedAt"
            FROM mira_runs WHERE owner=$1 AND conversation_id=$2 ORDER BY id DESC LIMIT 1
        ) r"#).bind(owner).bind(q.id).fetch_optional(&mut *tx).await?;
    let mut tools = if let Some(run) = run.as_ref() {
        let id: Uuid = serde_json::from_value(run["id"].clone())?;
        sqlx::query_scalar::<_,Value>(r#"SELECT to_jsonb(t) FROM (
            SELECT id,tool,state,message,created_at::text AS "createdAt",finished_at::text AS "finishedAt"
            FROM mira_tool_receipts WHERE run_id=$1 ORDER BY created_at DESC,id DESC LIMIT 32) t"#)
            .bind(id).fetch_all(&mut *tx).await?
    } else {
        Vec::new()
    };
    tools.reverse();
    tx.commit().await?;
    Ok(
        json!({"conversation":conversation,"tools":tools,"messages":messages,"run":run,"nextCursor":next_cursor}),
    )
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_conversations_list" => {
            let q: List = serde_json::from_value(input)?;
            let rows=sqlx::query_scalar::<_,Value>(r#"SELECT to_jsonb(s) FROM (
                SELECT c.id,c.title,c.version,c.archived_at::text AS "archivedAt",c.created_at::text AS "createdAt",
                    to_char(c.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "updatedAt"
                FROM mira_conversations c WHERE c.owner=$1 AND c.deleted_at IS NULL AND (c.archived_at IS NOT NULL)=$2
                    AND (NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual)
                        OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual))
                    AND ($3::uuid IS NULL OR (c.updated_at,c.id)<($4::timestamptz,$3))
                    AND (strpos(lower(c.title),lower($5))>0 OR EXISTS(SELECT 1 FROM mira_messages m WHERE m.conversation_id=c.id AND strpos(lower(m.content),lower($5))>0))
                ORDER BY c.updated_at DESC,c.id DESC LIMIT 30) s"#)
                .bind(owner).bind(q.archived).bind(q.before.as_ref().map(|c| c.id))
                .bind(q.before.as_ref().map(|c| c.updated_at)).bind(bounded(&q.search,0,160)?).fetch_all(pool).await?;
            let last = (rows.len() == 30)
                .then(|| json!({"id":rows[29]["id"],"updatedAt":rows[29]["updatedAt"]}));
            Ok(json!({"rows":rows,"nextCursor":last}))
        }
        "mira_conversations_read" => {
            read(pool, owner, serde_json::from_value(input)?).await
        }
        "mira_conversations_change" => super::lifecycle::change(pool, owner, input).await,
        "mira_conversations_create" => {
            let q: Create = serde_json::from_value(input)?;
            let id = q.id.unwrap_or_else(Uuid::now_v7);
            let mut tx = pool.begin().await?;
            let changed=sqlx::query("INSERT INTO mira_conversations(id,owner,title) VALUES($1,$2,$3) ON CONFLICT(id) DO NOTHING")
                .bind(id).bind(owner).bind(bounded(&q.title,1,160)?).execute(&mut *tx).await?;
            if changed.rows_affected()==1 {
                crate::event(&mut tx,owner,"conversation.created",&id.to_string()).await?;
            } else if !sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM mira_conversations WHERE id=$1 AND owner=$2 AND archived_at IS NULL AND deleted_at IS NULL)")
                .bind(id).bind(owner).fetch_one(&mut *tx).await? {
                return Err(Error::missing("Conversation is unavailable."));
            }
            tx.commit().await?;
            Ok(json!({"id":id}))
        }
        "mira_conversations_rename" => {
            let q: Rename = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            let changed=sqlx::query("UPDATE mira_conversations SET title=$4,updated_at=now(),version=version+1 WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL")
                .bind(q.id).bind(owner).bind(q.version).bind(bounded(&q.title,1,160)?).execute(&mut *tx).await?;
            require_changed(changed.rows_affected())?;
            crate::event(&mut tx, owner, "conversation.renamed", &q.id.to_string())
                .await?;
            tx.commit().await?;
            Ok(Value::Null)
        }
        _ => Err(Error::missing("Unknown conversation operation.")),
    }
}
