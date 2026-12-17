//! The operator's Git view. Read the existing job artifacts, workspace
//! receipts and PR records in place. Only an owned chat or task can request
//! a specific PR. The account check in Settings can receive only a verdict.
use super::*;
use crate::{attachments, mcp::serialized_schema};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sqlx::{PgConnection, types::Json};
mod inspect;

pub(super) use inspect::{expire, repository_check};
pub(super) const OPS: &[Operation] = &[
    Operation::operator::<History>(
        "mira_git_history",
        "List the changes, checks and pull requests linked to a chat or task.",
    ),
    Operation::operator::<Source>(
        "mira_git_source",
        "Read a recorded patch or structured edit plan in its original context.",
    ),
    Operation::operator::<Link>(
        "mira_git_link",
        "Link a Homelab pull request without changing GitHub.",
    ),
    Operation::operator::<Unlink>(
        "mira_git_unlink",
        "Remove a manually added reference, keeping its pull request.",
    ),
    Operation::operator::<inspect::Request>(
        "mira_git_inspect",
        "Ask the verified executor to fetch one page of files on a linked pull request.",
    ),
    Operation::operator::<inspect::Poll>(
        "mira_git_result",
        "Read one short-lived page of a pull request inspection.",
    ),
];

pub(super) fn output_schema(op: &str) -> Option<Value> {
    Some(match op {
        "mira_git_history" => serialized_schema::<Listing>(),
        "mira_git_link" | "mira_git_unlink" | "mira_git_inspect" => {
            serialized_schema::<Record>()
        }
        "mira_git_source" => serialized_schema::<Content>(),
        "mira_git_result" => serialized_schema::<inspect::Observation>(),
        _ => return None,
    })
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Target {
    Chat { id: Uuid },
    Task { id: Uuid },
}

struct Context {
    chats: Vec<Uuid>,
    task: Option<Uuid>,
}

impl Target {
    fn key(self) -> (Option<Uuid>, Option<Uuid>) {
        match self {
            Self::Chat { id } => (Some(id), None),
            Self::Task { id } => (None, Some(id)),
        }
    }

    async fn context(
        self,
        db: &mut PgConnection,
        owner: &str,
        write: bool,
    ) -> Result<Context, Error> {
        let (chat, task) = self.key();
        if let Some(id) = task {
            sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_tasks WHERE owner=$1 AND id=$2 AND deleted_at IS NULL FOR SHARE")
                .bind(owner).bind(id).fetch_optional(&mut *db).await?.ok_or_else(||Error::missing("Task not found."))?;
        } else {
            sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE owner=$1 AND id=$2 AND deleted_at IS NULL
                AND (NOT $3 OR archived_at IS NULL) FOR SHARE")
                .bind(owner).bind(chat).bind(write).fetch_optional(&mut *db).await?.ok_or_else(||Error::missing("Conversation not found."))?;
        }
        let chats=sqlx::query_scalar::<_,Uuid>("WITH RECURSIVE roots AS (
            SELECT $2::uuid AS id WHERE $2 IS NOT NULL
            UNION SELECT conversation_id FROM mira_tasks WHERE owner=$1 AND id=$3 AND deleted_at IS NULL
            UNION SELECT conversation_id FROM mira_runs WHERE owner=$1 AND task_id=$3
        ), threads AS (
            SELECT c.id FROM roots r JOIN mira_conversations c ON c.id=r.id AND c.owner=$1 AND c.deleted_at IS NULL
            UNION SELECT c.id FROM threads t JOIN mira_runs r ON r.conversation_id=t.id AND r.owner=$1
            JOIN mira_conversations c ON c.parent_run_id=r.id AND c.owner=$1 AND c.deleted_at IS NULL)
            SELECT id FROM threads").bind(owner).bind(chat).bind(task).fetch_all(&mut *db).await?;
        Ok(Context { chats, task })
    }
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct History {
    target: Target,
    before: Option<Cursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Cursor {
    created_at: DateTime<Utc>,
    id: Uuid,
    kind: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Entry {
    id: Uuid,
    kind: String,
    title: String,
    state: String,
    number: Option<i32>,
    base: Option<String>,
    head: Option<String>,
    branch: Option<String>,
    check_id: Option<Uuid>,
    check_state: Option<String>,
    can_unlink: bool,
    passed: bool,
    patch: Option<Uuid>,
    plan: Option<Uuid>,
    path: Option<String>,
    created_at: DateTime<Utc>,
    updated_at: DateTime<Utc>,
}
#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Listing {
    rows: Vec<Entry>,
    next_cursor: Option<Cursor>,
    /// Whether the dedicated integration is live and the owner permits GitHub access.
    can_inspect: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Link {
    target: Target,
    #[schemars(range(min = 1))]
    number: i32,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Unlink {
    target: Target,
    id: Uuid,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Source {
    target: Target,
    id: Uuid,
}

#[derive(Serialize, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase", deny_unknown_fields)]
enum Content {
    Diff { text: String },
    Plan { plan: homelab_workspace::Plan },
}

impl Context {
    async fn contains(
        &self,
        db: &mut PgConnection,
        owner: &str,
        number: i32,
    ) -> Result<bool, Error> {
        Ok(sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT FROM mira_git_links l WHERE l.owner=$1
            AND (l.conversation_id=ANY($2) OR l.task_id=$3) AND number=$4) OR EXISTS(SELECT FROM mira_code_publications p
            WHERE p.owner=$1 AND (p.conversation_id=ANY($2) OR (p.conversation_id IS NULL AND EXISTS(SELECT FROM mira_code_jobs j WHERE j.owner=p.owner AND j.id=p.check_id AND j.task_id=$3))) AND coalesce(number,(observation->'pullRequest'->>'number')::integer)=$4)")
            .bind(owner).bind(&self.chats).bind(self.task).bind(number).fetch_one(db).await?)
    }
    async fn linked(
        &self,
        db: &mut PgConnection,
        owner: &str,
        number: i32,
    ) -> Result<(), Error> {
        if number < 1 || !self.contains(db, owner, number).await? {
            return Err(Error::missing("This pull request is not linked here."));
        }
        Ok(())
    }
}

async fn history(pool: &PgPool, owner: &str, q: History) -> Result<Value, Error> {
    let mut db = pool.acquire().await?;
    let scope = q.target.context(&mut db, owner, false).await?;
    let before = q.before.as_ref();
    let mut rows =
        sqlx::query_scalar::<_, Json<Entry>>(include_str!("git_view/history.sql"))
            .bind(owner)
            .bind(&scope.chats)
            .bind(scope.task)
            .bind(before.map(|c| c.created_at))
            .bind(before.map(|c| c.id))
            .bind(before.map(|c| c.kind.as_str()))
            .bind(q.target.key().0)
            .fetch_all(&mut *db)
            .await?;
    let more = rows.len() > 20;
    rows.truncate(20);
    let next_cursor = rows.last().filter(|_| more).map(|r| Cursor {
        created_at: r.created_at,
        id: r.id,
        kind: r.kind.clone(),
    });
    let can_inspect = if rows.iter().any(|r| r.number.is_some()) {
        inspect::permission(&mut db, owner).await?.is_some()
    } else {
        false
    };
    Ok(json!(Listing {
        rows: rows.into_iter().map(|r| r.0).collect(),
        next_cursor,
        can_inspect
    }))
}

async fn source(pool: &PgPool, owner: &str, q: Source) -> Result<Value, Error> {
    let mut db = pool.acquire().await?;
    let scope = q.target.context(&mut db, owner, false).await?;
    let (name,bytes,sha,commit)=sqlx::query_as::<_,(String,i32,String,Option<String>)>(
        "SELECT a.name,a.bytes,a.sha256,s.commit FROM mira_attachments a JOIN LATERAL (
            SELECT NULL::text AS commit FROM mira_code_jobs j WHERE j.owner=a.owner AND (j.conversation_id=ANY($3) OR j.task_id=$4)
              AND a.name='changes.txt' AND j.files @> jsonb_build_array(jsonb_build_object('id',a.id,'name',a.name))
            UNION ALL
            SELECT t.file_change->>'commit' FROM mira_runs r JOIN mira_tool_receipts t ON t.run_id=r.id
              WHERE r.owner=a.owner AND r.conversation_id=ANY($3) AND a.name='edits.json'
              AND t.tool='mira_code_workspace_snapshot' AND t.state='succeeded' AND t.file_change->>'editsId'=a.id::text
        ) s ON true WHERE a.owner=$1 AND a.id=$2 AND a.bytes BETWEEN 1 AND 1048576 AND a.deleted_at IS NULL AND a.ready_at IS NOT NULL")
        .bind(owner).bind(q.id).bind(&scope.chats).bind(scope.task).fetch_optional(&mut *db).await?
        .ok_or_else(||Error::missing("This version is no longer available here."))?;
    drop(db);
    let bytes = attachments::verified_bytes(q.id, bytes, &sha).await?;
    let data = if name == "changes.txt" {
        Content::Diff {
            text: String::from_utf8(bytes)
                .map_err(|_| Error::bad("The patch is not UTF-8."))?,
        }
    } else {
        let plan = homelab_workspace::Plan::parse(
            &bytes,
            &commit.ok_or_else(|| Error::bad("The base revision is missing."))?,
        )
        .map_err(Error::bad)?;
        Content::Plan { plan }
    };
    Ok(json!(data))
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    match op {
        "mira_git_history" => {
            return history(pool, owner, serde_json::from_value(input)?).await;
        }
        "mira_git_source" => {
            return source(pool, owner, serde_json::from_value(input)?).await;
        }
        "mira_git_inspect" => {
            return inspect::request(pool, owner, serde_json::from_value(input)?).await;
        }
        "mira_git_result" => {
            return inspect::poll(pool, owner, serde_json::from_value(input)?).await;
        }
        _ => {}
    }
    let mut tx = pool.begin().await?;
    let (id, action) = match op {
        "mira_git_link" => {
            let q: Link = serde_json::from_value(input)?;
            if q.number < 1 {
                return Err(Error::bad("Enter a Homelab pull request number."));
            }
            let scope = q.target.context(&mut tx, owner, true).await?;
            if scope.contains(&mut tx, owner, q.number).await? {
                return Err(Error::conflict("This pull request is already linked."));
            }
            let id = Uuid::now_v7();
            let (chat, task) = q.target.key();
            let added = sqlx::query(
                "INSERT INTO mira_git_links(id,owner,conversation_id,task_id,number)
                VALUES($1,$2,$3,$4,$5) ON CONFLICT DO NOTHING",
            )
            .bind(id)
            .bind(owner)
            .bind(chat)
            .bind(task)
            .bind(q.number)
            .execute(&mut *tx)
            .await?;
            require_changed(added.rows_affected())?;
            (id, "git.linked")
        }
        "mira_git_unlink" => {
            let q: Unlink = serde_json::from_value(input)?;
            q.target.context(&mut tx, owner, true).await?;
            let (chat, task) = q.target.key();
            let changed=sqlx::query("DELETE FROM mira_git_links WHERE owner=$1 AND id=$2
                AND conversation_id IS NOT DISTINCT FROM $3 AND task_id IS NOT DISTINCT FROM $4")
                .bind(owner).bind(q.id).bind(chat).bind(task).execute(&mut *tx).await?;
            require_changed(changed.rows_affected())?;
            (q.id, "git.unlinked")
        }
        _ => return Err(Error::missing("Unknown Git operation.")),
    };
    crate::event(&mut tx, owner, action, &id.to_string()).await?;
    tx.commit().await?;
    Ok(json!(Record { id }))
}
