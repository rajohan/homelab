pub(super) mod output;
use super::*;
use chrono::{DateTime, Utc};
pub(super) use output::output_schema;
use sqlx::types::Json;

const READ: &str = "mira:conversations:read";
const WRITE: &str = "mira:conversations:write";
pub(super) const OPS: &[Operation] = &[
    Operation::operator::<ShowPane>(
        "mira_workspace_show",
        "Show Browser or Subagents beside this chat when the operator asks to see it or needs to interact. Open the requested browser first if needed. Leave the pane alone during background work. Showing a pane does not start the browser or grant control.",
    ),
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
    Operation::new::<FileInput>(
        "mira_conversations_file",
        "File a versioned conversation in one of the operator's folders, or take it out of its folder.",
        WRITE,
    ),
    Operation::new::<super::lifecycle::Change>(
        "mira_conversations_change",
        "Archive, restore or delete a versioned conversation once its work has finished.",
        WRITE,
    ),
];
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Pane {
    Browser,
    Subagents,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct ShowPane {
    tab: Pane,
}

pub(super) async fn show(
    tx: &mut turns::Tx<'_>,
    run: &authority::RunPrincipal,
    receipt: Uuid,
    input: Value,
) -> Result<Value, Error> {
    let q: ShowPane = serde_json::from_value(input)?;
    let tab = match q.tab {
        Pane::Browser => "browser",
        Pane::Subagents => "subagents",
    };
    let shown = sqlx::query("WITH access AS (
        SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','active')
            AND (expires_at IS NULL OR expires_at>clock_timestamp()) ORDER BY id DESC LIMIT 1
    ) UPDATE mira_runs SET workspace_request=jsonb_strip_nulls(jsonb_build_object('id',$4::uuid,'tab',$5::text,
        'accessId',CASE WHEN $5='browser' THEN (SELECT id FROM access) END))
      WHERE id=$3 AND owner=$1 AND conversation_id=$2 AND manual AND automation_id IS NULL
        AND ($5='subagents' OR EXISTS(SELECT FROM access))")
        .bind(run.owner()).bind(run.chat()).bind(run.id()).bind(receipt).bind(tab).execute(&mut **tx).await?;
    if shown.rows_affected() != 1 {
        return Err(Error::conflict(
            "The run or requested browser is no longer open.",
        ));
    }
    crate::events::append(
        tx,
        run.owner(),
        "conversation.workspace_shown",
        &run.chat().to_string(),
    )
    .await?;
    Ok(json!(output::Shown { requested: q.tab }))
}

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
    /// Only the threads of this channel.
    channel: Option<Uuid>,
    /// Only the conversations of this agent outside any channel.
    agent: Option<Uuid>,
    /// Only the conversations filed in this folder.
    folder: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileInput {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    /// The folder. Leave out to take the conversation out of its folder.
    folder: Option<Uuid>,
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
    let conversation = sqlx::query_scalar::<_, Json<output::Details>>(
        r#"
        SELECT to_jsonb(c) FROM (
            SELECT id,title,version,settings,channel_id AS "channelId",folder_id AS "folderId",
                archived_at::text AS "archivedAt",
                created_at::text AS "createdAt",updated_at::text AS "updatedAt"
            FROM mira_conversations WHERE owner=$1 AND id=$2 AND deleted_at IS NULL
        ) c"#,
    )
    .bind(owner)
    .bind(q.id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| Error::missing("Conversation not found."))?;
    let mut messages =
        sqlx::query_scalar::<_, Json<output::Message>>(include_str!("transcript.sql"))
            .bind(owner)
            .bind(q.id)
            .bind(q.before)
            .fetch_all(&mut *tx)
            .await?;
    messages.reverse();
    let next_cursor = (messages.len() == 50).then(|| messages[0].id);
    let run=sqlx::query_scalar::<_,Json<output::Run>>(r#"
        SELECT to_jsonb(r) FROM (
            SELECT id,manual,workspace_request AS "workspaceRequest", coalesce(effective_settings->>'model',settings->>'model') AS model,
                coalesce(effective_settings,settings)->>'effort' AS effort,coalesce(effective_settings,settings)->>'serviceTier' AS "serviceTier",
                effective_settings IS NOT NULL AS "settingsResolved",conversation_id AS "conversationId",automation_id AS "automationId",
                task_id AS "taskId",activity,state,cancel_requested AS "cancelRequested",message,created_at::text AS "createdAt",
                started_at::text AS "startedAt",finished_at::text AS "finishedAt"
            FROM mira_runs WHERE owner=$1 AND conversation_id=$2 ORDER BY id DESC LIMIT 1
        ) r"#).bind(owner).bind(q.id).fetch_optional(&mut *tx).await?;
    let mut tools = if let Some(run) = run.as_ref() {
        let id = run.id;
        sqlx::query_scalar::<_,Json<output::Receipt>>(r#"SELECT to_jsonb(t) FROM (
            SELECT id,tool,state,message,created_at::text AS "createdAt",finished_at::text AS "finishedAt"
            FROM mira_tool_receipts WHERE run_id=$1 ORDER BY created_at DESC,id DESC LIMIT 32) t"#)
            .bind(id).fetch_all(&mut *tx).await?
    } else {
        Vec::new()
    };
    tools.reverse();
    let context = sqlx::query_scalar::<_, Json<output::Context>>(
        "SELECT jsonb_build_object('tokens',(usage->>'contextTokens')::bigint,
             'window',(usage->>'contextWindow')::bigint)
         FROM mira_runs WHERE owner=$1 AND conversation_id=$2 AND usage IS NOT NULL
         ORDER BY id DESC LIMIT 1",
    )
    .bind(owner)
    .bind(q.id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(json!(output::Transcript {
        conversation: conversation.0,
        tools: tools.into_iter().map(|r| r.0).collect(),
        messages: messages.into_iter().map(|r| r.0).collect(),
        run: run.map(|r| r.0),
        context: context.map(|r| r.0),
        next_cursor
    }))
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
            let rows=sqlx::query_scalar::<_,Json<output::Summary>>(r#"SELECT to_jsonb(s) FROM (
                SELECT c.id,c.title,c.version,c.channel_id AS "channelId",c.folder_id AS "folderId",
                    c.archived_at::text AS "archivedAt",c.created_at::text AS "createdAt",
                    to_char(c.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "updatedAt"
                FROM mira_conversations c WHERE c.owner=$1 AND c.deleted_at IS NULL AND (c.archived_at IS NOT NULL)=$2
                    AND c.parent_run_id IS NULL
                    AND (NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual)
                        OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual))
                    AND ($3::uuid IS NULL OR (c.updated_at,c.id)<($4::timestamptz,$3))
                    AND (strpos(lower(c.title),lower($5))>0 OR EXISTS(SELECT 1 FROM mira_messages m WHERE m.conversation_id=c.id AND strpos(lower(m.content),lower($5))>0))
                    AND ($6::uuid IS NULL OR c.channel_id=$6)
                    AND ($7::uuid IS NULL OR (c.channel_id IS NULL AND c.settings->>'agent'=$7::text))
                    AND ($8::uuid IS NULL OR c.folder_id=$8)
                ORDER BY c.updated_at DESC,c.id DESC LIMIT 30) s"#)
                .bind(owner).bind(q.archived).bind(q.before.as_ref().map(|c| c.id))
                .bind(q.before.as_ref().map(|c| c.updated_at)).bind(bounded(&q.search,0,160)?)
                .bind(q.channel).bind(q.agent).bind(q.folder).fetch_all(pool).await?;
            let next_cursor =
                rows.last()
                    .filter(|_| rows.len() == 30)
                    .map(|r| output::Next {
                        id: r.id,
                        updated_at: &r.updated_at,
                    });
            Ok(json!(super::output::Page {
                rows: rows.iter().map(|r| &r.0).collect(),
                next_cursor
            }))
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
        "mira_conversations_file" => {
            let q: FileInput = serde_json::from_value(input)?;
            let mut tx = pool.begin().await?;
            if let Some(folder) = q.folder
                && !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM mira_folders WHERE id=$1 AND owner=$2)",
                )
                .bind(folder)
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?
            {
                return Err(Error::missing("Folder not found."));
            }
            // Filing is no activity, so the conversation keeps its place in the list.
            let changed = sqlx::query(
                "UPDATE mira_conversations SET folder_id=$4,version=version+1
                 WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .bind(q.folder)
            .execute(&mut *tx)
            .await?;
            require_changed(changed.rows_affected())?;
            crate::event(&mut tx, owner, "conversation.filed", &q.id.to_string()).await?;
            tx.commit().await?;
            Ok(Value::Null)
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
