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
        "Show Browser, Assignments or Git (linked pull requests, checks and file changes) beside this chat when the operator asks to see it or needs to interact. Open the requested browser first if needed. Leave the pane alone during background work. Showing a pane does not start the browser or grant control.",
    ),
    Operation::new::<List>(
        "mira_conversations_list",
        "Search conversations and page through active or archived chats. Archived results can be split by manual or automatic task archival.",
        READ,
    ),
    Operation::operator::<Resume>(
        "mira_conversations_resume",
        "Open the last viewed active chat if available, otherwise the newest listed chat.",
    ),
    Operation::new::<Count>(
        "mira_conversations_count",
        "Count matching conversations and how many of them were archived automatically by tasks.",
        READ,
    ),
    Operation::new::<unread::Totals>(
        "mira_conversations_unread",
        "Count the operator's unread messages in active conversations, in all, in each channel, for each agent and for Mira. A message is unread when it completed after the last one the operator read and came from Mira or an agent.",
        READ,
    ),
    Operation::new::<Read>(
        "mira_conversations_read",
        "Read a conversation, its messages and latest run.",
        READ,
    ),
    Operation::new::<unread::MarkRead>(
        "mira_conversations_mark_read",
        "Mark a conversation read through one of its messages, by default its newest. Messages already read stay read.",
        WRITE,
    ),
    Operation::new::<unread::MarkUnread>(
        "mira_conversations_mark_unread",
        "Mark a conversation unread from one of its messages, by default its newest completed message from Mira or an agent. Messages already unread stay unread.",
        WRITE,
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
    Operation::operator::<FileInput>(
        "mira_conversations_file",
        "Move a versioned conversation into a channel as a thread its leader answers, or out of any channel to an agent or Mira. Optionally restore or archive it in the same transaction. A move that changes who answers is refused while a run of the conversation is queued or running.",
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
    Assignments,
    Git,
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
        Pane::Assignments => "assignments",
        Pane::Git => "git",
    };
    let shown = sqlx::query("WITH access AS (
        SELECT id FROM mira_browser_access WHERE owner=$1 AND conversation_id=$2 AND state IN ('pending','active')
            AND (expires_at IS NULL OR expires_at>clock_timestamp()) ORDER BY id DESC LIMIT 1
    ) UPDATE mira_runs SET workspace_request=jsonb_strip_nulls(jsonb_build_object('id',$4::uuid,'tab',$5::text,
        'accessId',CASE WHEN $5='browser' THEN (SELECT id FROM access) END))
      WHERE id=$3 AND owner=$1 AND conversation_id=$2 AND manual AND automation_id IS NULL
        AND ($5 IN ('assignments','git') OR EXISTS(SELECT FROM access))")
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
#[serde(rename_all = "lowercase")]
enum ArchiveSource {
    Manual,
    Tasks,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct List {
    before: Option<Cursor>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    #[serde(default)]
    archived: bool,
    /// Only for archived chats. Omit for the combined archive.
    archive_source: Option<ArchiveSource>,
    /// Only the threads of this channel.
    channel: Option<Uuid>,
    /// Only the conversations of this agent outside any channel.
    agent: Option<Uuid>,
    /// Only Mira's own conversations: in no channel and with no agent.
    #[serde(default)]
    mira: bool,
    /// Only conversations with unread messages.
    #[serde(default)]
    unread: bool,
}
#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Resume {
    id: Option<Uuid>,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Count {
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    #[serde(default)]
    archived: bool,
    /// Only conversations with unread messages.
    #[serde(default)]
    unread: bool,
}

/// Exclude delegated assignments and unattended automation chats from history.
macro_rules! visible_in_history {
    () => {
        "c.parent_run_id IS NULL
            AND (NOT EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND NOT r.manual)
                OR EXISTS(SELECT 1 FROM mira_runs r WHERE r.conversation_id=c.id AND r.manual))"
    };
}
macro_rules! listed {
    () => {
        concat!(
            "c.owner=$1 AND c.deleted_at IS NULL AND (c.archived_at IS NOT NULL)=$2 AND ",
            visible_in_history!(),
            " AND (strpos(lower(c.title),lower($3))>0 OR EXISTS(SELECT 1 FROM mira_messages m
                WHERE m.conversation_id=c.id AND strpos(lower(m.content),lower($3))>0))"
        )
    };
}

// A restored task chat can later be archived by hand. Match the latest archive
// actor used by task recovery, once per owner rather than once per result row.
macro_rules! task_archive {
    () => {
        "c.id::text IN (
            SELECT target FROM (
                SELECT DISTINCT ON (target) target, actor
                FROM mira_audit WHERE owner=$1 AND action='conversation.archive'
                ORDER BY target, created_at DESC, id DESC
            ) latest WHERE starts_with(actor, 'mira:task:')
        )"
    };
}

/// The messages of conversation `c` that can be unread: each completed message from Mira or
/// an agent, as the transcript shows it (`p`), with the record it is part of (`m`). The
/// operator's own messages never count.
macro_rules! countable {
    () => {
        "mira_message_replies p JOIN mira_messages m ON m.id=p.message_id
            WHERE p.conversation_id=c.id AND m.speech_id IS NULL AND (m.role='assistant' OR m.sender IS NOT NULL)
            AND (p.completed OR (m.parts='[]'::jsonb AND m.state='completed'))"
    };
}

/// The messages of conversation `c` the operator has not read: those after its read marker.
macro_rules! unread_messages {
    () => {
        concat!(
            countable!(),
            " AND p.id>coalesce(c.read_through,'00000000-0000-0000-0000-000000000000'::uuid)"
        )
    };
}

/// How many messages of conversation `c` are unread, counted up to 100.
macro_rules! unread_count {
    () => {
        concat!(
            "(SELECT count(*) FROM (SELECT 1 FROM ",
            unread_messages!(),
            " LIMIT 100) u)"
        )
    };
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct FileInput {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    /// Restore (false) or archive (true) as part of the move. Omit to preserve archive status.
    archived: Option<bool>,
    /// Make the conversation a thread of this channel. Leave out to take it out of any
    /// channel.
    channel: Option<Uuid>,
    /// The agent that answers the conversation, null for Mira. Leave out for a channel's
    /// leader, or Mira outside a channel.
    #[serde(default, deserialize_with = "given")]
    #[schemars(with = "Option<Uuid>")]
    agent: Option<Option<Uuid>>,
}

/// Tell a field given as null from one left out.
fn given<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<Uuid>>, D::Error> {
    Option::<Uuid>::deserialize(d).map(Some)
}

/// The agent a conversation runs as, when it still exists: one whose agent was deleted
/// runs as Mira. `c` is the conversation.
macro_rules! agent_of {
    () => {
        "(SELECT a.id FROM mira_agents a WHERE a.owner=c.owner AND a.id::text=c.settings->>'agent')"
    };
}

// Declared after the SQL fragments above, which it uses.
pub(super) mod unread;

/// Move a conversation into a channel, or to an agent or Mira out of any channel. A move
/// that changes who answers it is refused while a run of it is queued or running.
async fn file(pool: &PgPool, owner: &str, q: FileInput) -> Result<Value, Error> {
    let mut tx = pool.begin().await?;
    if q.archived.is_some() {
        lock_controls(&mut tx, owner).await?;
    }
    let leader = match q.channel {
        Some(channel) => sqlx::query_scalar::<_, Option<Uuid>>(
            "SELECT leader FROM mira_channels WHERE owner=$1 AND id=$2",
        )
        .bind(owner)
        .bind(channel)
        .fetch_optional(&mut *tx)
        .await?
        .ok_or_else(|| Error::missing("Channel not found."))?,
        None => None,
    };
    // A thread belongs to the channel's leader, as a new one does, unless the move names
    // who answers, as one taken back to where it was does.
    let agent = match q.agent {
        None => leader,
        Some(agent) => {
            if let Some(agent) = agent
                && !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT 1 FROM mira_agents WHERE id=$1 AND owner=$2)",
                )
                .bind(agent)
                .bind(owner)
                .fetch_one(&mut *tx)
                .await?
            {
                return Err(Error::missing("Agent not found."));
            }
            agent
        }
    };
    let (channel, current) = sqlx::query_as::<_, (Option<Uuid>, Option<Uuid>)>(concat!(
        "SELECT c.channel_id,",
        agent_of!(),
        " FROM mira_conversations c
         WHERE c.id=$1 AND c.owner=$2 AND c.version=$3 AND c.deleted_at IS NULL
           AND ($4::boolean IS NULL OR (c.archived_at IS NULL)=$4)
         FOR UPDATE OF c"
    ))
    .bind(q.id)
    .bind(owner)
    .bind(q.version)
    .bind(q.archived)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or_else(|| {
        Error::conflict(
            "The record changed or is unavailable. Refresh before continuing.",
        )
    })?;
    // Leaving a channel for its leader keeps who answers; another channel or agent does not.
    let answers = agent != current || q.channel.is_some_and(|to| channel != Some(to));
    if answers
        && sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM mira_runs WHERE owner=$1 AND conversation_id=$2
                AND state IN ('queued','running'))",
        )
        .bind(owner)
        .bind(q.id)
        .fetch_one(&mut *tx)
        .await?
    {
        return Err(Error::conflict(
            "Stop the active run, or let it finish, before moving the conversation to another channel or agent.",
        ));
    }
    // Moving alone keeps the list position. A simultaneous archive or restore
    // uses the normal lifecycle, including retirement and audit, under this lock.
    let version = sqlx::query_scalar::<_, i32>(
        "UPDATE mira_conversations SET channel_id=$3,
            settings=CASE WHEN $4::uuid IS NULL THEN settings-'agent'
                ELSE jsonb_set(settings,'{agent}',to_jsonb($4::uuid::text)) END,
            version=version+1
         WHERE id=$1 AND owner=$2 RETURNING version",
    )
    .bind(q.id)
    .bind(owner)
    .bind(q.channel)
    .bind(agent)
    .fetch_one(&mut *tx)
    .await?;
    crate::event(&mut tx, owner, "conversation.moved", &q.id.to_string()).await?;
    let version = match q.archived {
        Some(archived) => {
            super::lifecycle::set_archived(&mut tx, owner, q.id, archived).await?
        }
        None => version,
    };
    tx.commit().await?;
    Ok(json!(output::Moved {
        version,
        channel_id: q.channel,
        agent_id: agent,
    }))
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
        concat!(
            r#"
        SELECT to_jsonb(s) FROM (
            SELECT c.id,c.title,c.version,c.settings,c.channel_id AS "channelId",
                "#,
            agent_of!(),
            r#" AS "agentId",c.archived_at::text AS "archivedAt",
                c.created_at::text AS "createdAt",c.updated_at::text AS "updatedAt",
                c.read_through AS "readThrough",
                CASE WHEN c.parent_run_id IS NOT NULL THEN coalesce(
                    (SELECT jsonb_build_object('askedIn',parent.id,'by',coalesce(a.name,
                        CASE WHEN p.settings->>'agent' IS NOT NULL THEN 'Former specialist'
                             WHEN parent.parent_run_id IS NOT NULL THEN 'Helper' END))
                     FROM mira_runs p JOIN mira_conversations parent ON parent.id=p.conversation_id
                        AND parent.owner=p.owner AND parent.deleted_at IS NULL
                     LEFT JOIN mira_agents a ON a.owner=p.owner AND a.id::text=p.settings->>'agent'
                     WHERE p.id=c.parent_run_id AND p.owner=c.owner),
                    jsonb_build_object('by','Unavailable')) END AS assignment,
                (EXISTS(SELECT FROM mira_git_links l WHERE l.owner=c.owner AND l.conversation_id=c.id)
                  OR EXISTS(SELECT FROM mira_code_publications p WHERE p.owner=c.owner AND p.conversation_id=c.id)
                  OR EXISTS(SELECT FROM mira_code_jobs j WHERE j.owner=c.owner AND j.conversation_id=c.id)
                  OR EXISTS(SELECT FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
                    WHERE r.conversation_id=c.id AND r.owner=c.owner AND t.file_change IS NOT NULL AND t.state='succeeded')) AS "hasGit",
                EXISTS(SELECT 1 FROM mira_runs p JOIN mira_conversations child
                    ON child.parent_run_id=p.id AND child.owner=p.owner AND child.deleted_at IS NULL
                    WHERE p.conversation_id=c.id AND p.owner=c.owner) AS "hasAssignments","#,
            unread_count!(),
            r#" AS unread
            FROM mira_conversations c WHERE c.owner=$1 AND c.id=$2 AND c.deleted_at IS NULL
        ) s"#
        ),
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
    // Each emoji a message was given once, in the order it was first given, with who gave
    // it in turn.
    let reactions = sqlx::query_scalar::<_, Json<output::Reaction>>(
        "SELECT jsonb_build_object('messageId',g.reply_id,'emoji',g.emoji,'reactors',g.reactors)
         FROM (SELECT x.reply_id,x.emoji,min(x.created_at) AS first,
                 jsonb_agg(jsonb_strip_nulls(jsonb_build_object('kind',x.reactor,'name',a.name))
                     ORDER BY x.created_at,x.id) AS reactors
             FROM mira_message_reactions x LEFT JOIN mira_agents a ON a.id=x.agent_id
             WHERE x.conversation_id=$1 GROUP BY x.reply_id,x.emoji) g
         ORDER BY g.reply_id DESC,g.first,g.emoji LIMIT 1000",
    )
    .bind(q.id)
    .fetch_all(&mut *tx)
    .await?;
    // A team shows its actual lead and partner, including solo takeovers.
    // An ordinary run keeps the chosen model until the reply names its fallback.
    let run=sqlx::query_scalar::<_,Json<output::Run>>(concat!(r#"
        SELECT to_jsonb(latest) FROM (
            SELECT r.id,r.manual,coalesce((SELECT p.id FROM mira_message_replies p
          WHERE p.message_id=r.assistant_message_id AND p.conversation_id=r.conversation_id
          ORDER BY p."offset" DESC,p.id DESC LIMIT 1),r.assistant_message_id) AS "replyId",
                coalesce((SELECT jsonb_agg(f.details->'trace' ORDER BY f.id) FROM mira_flow_runs f
                    WHERE f.owner=r.owner AND f.parent_run_id=r.id AND f.details ? 'trace'),'[]'::jsonb) AS flows,
                r.workspace_request AS "workspaceRequest",coalesce(k.chosen->>'model',r.settings->>'model') AS model,
                k.chosen->>'effort' AS effort,k.chosen->>'serviceTier' AS "serviceTier",
                k.chosen->>'collaborationModel' AS "collaborationModel",
                r.effective_settings IS NOT NULL AS "settingsResolved",r.conversation_id AS "conversationId",r.automation_id AS "automationId",
                t.id AS "taskId","#, super::runs::agent_name!("NULL"), r#",r.activity,r.state,r.cancel_requested AS "cancelRequested",r.message,r.created_at::text AS "createdAt",
                r.started_at::text AS "startedAt",r.finished_at::text AS "finishedAt"
            FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
            LEFT JOIN mira_tasks t ON t.id=r.task_id AND t.owner=r.owner AND t.deleted_at IS NULL
            CROSS JOIN LATERAL (SELECT CASE
                WHEN r.settings->>'collaborationModel' IS NOT NULL THEN coalesce(r.effective_settings,r.settings)
                WHEN jsonb_array_length(coalesce(r.effective_settings->'unavailable','[]'::jsonb))>0 THEN r.settings
                ELSE coalesce(r.effective_settings,r.settings) END AS chosen) k
            WHERE r.owner=$1 AND r.conversation_id=$2 ORDER BY r.id DESC LIMIT 1
        ) latest"#)).bind(owner).bind(q.id).fetch_optional(&mut *tx).await?;
    let mut tools = if let Some(run) = run.as_ref() {
        let id = run.id;
        sqlx::query_scalar::<_,Json<output::Receipt>>(concat!(include_str!("receipts.sql"),r#" SELECT to_jsonb(x) FROM (
                SELECT id, tool, state, message, job_status AS "jobStatus",
                    created_at::text AS "createdAt",finished_at::text AS "finishedAt"
                FROM receipts WHERE run_id=$2 ORDER BY created_at DESC,id DESC LIMIT 32) x"#))
            .bind(owner).bind(id).fetch_all(&mut *tx).await?
    } else {
        Vec::new()
    };
    tools.reverse();
    let context = sqlx::query_scalar::<_, Json<output::Context>>(
        "SELECT jsonb_build_object('tokens',(usage->>'contextTokens')::bigint,
             'window',usage->'contextWindow','runId',id,'model',usage->'model','reportedAt',usage->'reportedAt',
             'inputTokens',usage->'inputTokens','outputTokens',usage->'outputTokens',
             'cachedInputTokens',usage->'cachedInputTokens','compactAt',usage->'compactAt')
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
        reactions: reactions.into_iter().map(|r| r.0).collect(),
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
        "mira_conversations_resume" => {
            let q: Resume = serde_json::from_value(input)?;
            // A deliberate visit may be outside the first page or via a direct link.
            // Only the fallback uses the history filters and activity ordering.
            let id = sqlx::query_scalar::<_, Option<Uuid>>(concat!(
                "SELECT COALESCE(
                    (SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2
                       AND archived_at IS NULL AND deleted_at IS NULL),
                    (SELECT c.id FROM mira_conversations c WHERE c.owner=$1
                       AND c.archived_at IS NULL AND c.deleted_at IS NULL AND ",
                visible_in_history!(),
                " ORDER BY c.updated_at DESC,c.id DESC LIMIT 1))"
            ))
            .bind(owner)
            .bind(q.id)
            .fetch_one(pool)
            .await?;
            Ok(json!(Resume { id }))
        }
        "mira_conversations_list" => {
            let q: List = serde_json::from_value(input)?;
            if q.archive_source.is_some() && !q.archived {
                return Err(Error::bad(
                    "Choose an archive source only for archived conversations.",
                ));
            }
            let rows=sqlx::query_scalar::<_,Json<output::Summary>>(concat!(r#"SELECT to_jsonb(s) FROM (
                SELECT c.id,c.title,c.version,c.channel_id AS "channelId",
                    "#, agent_of!(), r#" AS "agentId",c.archived_at::text AS "archivedAt",
                    c.created_at::text AS "createdAt",
                    to_char(c.updated_at AT TIME ZONE 'UTC','YYYY-MM-DD"T"HH24:MI:SS.US"Z"') AS "updatedAt",
                    "#, unread_count!(), r#" AS unread
                FROM mira_conversations c WHERE "#, listed!(), r#"
                    AND ($4::uuid IS NULL OR (c.updated_at,c.id)<($5::timestamptz,$4))
                    AND ($6::uuid IS NULL OR c.channel_id=$6)
                    AND ($7::uuid IS NULL OR (c.channel_id IS NULL AND c.settings->>'agent'=$7::text))
                    AND (NOT $8 OR (c.channel_id IS NULL AND "#, agent_of!(), r#" IS NULL))
                    AND (NOT $9 OR EXISTS(SELECT 1 FROM "#, unread_messages!(), r#"))
                    AND ($10::boolean IS NULL OR $10=("#, task_archive!(), r#"))
                ORDER BY c.updated_at DESC,c.id DESC LIMIT 30) s"#))
                .bind(owner).bind(q.archived).bind(bounded(&q.search,0,160)?)
                .bind(q.before.as_ref().map(|c| c.id)).bind(q.before.as_ref().map(|c| c.updated_at))
                .bind(q.channel).bind(q.agent).bind(q.mira).bind(q.unread)
                .bind(q.archive_source.map(|s| matches!(s, ArchiveSource::Tasks)))
                .fetch_all(pool).await?;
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
        "mira_conversations_count" => {
            let q: Count = serde_json::from_value(input)?;
            let (count, task_count) = sqlx::query_as::<_, (i64, i64)>(concat!(
                "SELECT count(*),count(*) FILTER (WHERE $2 AND ",
                task_archive!(),
                ") FROM mira_conversations c WHERE ",
                listed!(),
                " AND (NOT $4 OR EXISTS(SELECT 1 FROM ",
                unread_messages!(),
                "))"
            ))
            .bind(owner)
            .bind(q.archived)
            .bind(bounded(&q.search, 0, 160)?)
            .bind(q.unread)
            .fetch_one(pool)
            .await?;
            Ok(json!(output::Counted { count, task_count }))
        }
        "mira_conversations_unread" => {
            let _: unread::Totals = serde_json::from_value(input)?;
            unread::totals(pool, owner).await
        }
        "mira_conversations_mark_read" => {
            unread::mark_read(pool, owner, serde_json::from_value(input)?).await
        }
        "mira_conversations_mark_unread" => {
            unread::mark_unread(pool, owner, serde_json::from_value(input)?).await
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
            file(pool, owner, serde_json::from_value(input)?).await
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
