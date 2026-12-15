use super::*;
pub(super) mod actions;
pub(super) mod code;
pub(super) mod execution;
mod history;
pub(super) mod mail;
pub(super) mod management;
mod output;
pub(super) mod publication;
pub(super) mod reviews;
pub(super) mod social;
pub(super) fn output_schema(name: &str) -> Option<Value> {
    output::schema(name)
}
use serde::Serialize;
use sqlx::Row;

#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Filter {
    before: Option<Uuid>,
    conversation_id: Option<Uuid>,
}
pub(super) const OPS: &[Operation] = &[
    Operation::new::<history::Query>(
        "mira_code_history",
        "List your code runs with their resulting pull requests, without fetching logs or patches.",
        "mira:code:read",
    ),
    Operation::new::<Filter>(
        "mira_code_jobs_list",
        "Read your code execution jobs, output, and selected results.",
        "mira:code:read",
    ),
    Operation::new::<Filter>(
        "mira_code_list",
        "Read your reviewed code changes, publication state, and results.",
        "mira:code:read",
    ),
    Operation::new::<Filter>(
        "mira_mail_drafts_list",
        "Read your outgoing mail drafts and delivery results.",
        "mira:mail:read",
    ),
    Operation::new::<Filter>(
        "mira_social_list",
        "Read your Moltbook drafts and publication status.",
        "mira:social:read",
    ),
    Operation::new::<Filter>(
        "mira_publications_list",
        "Read your website publications and their review state.",
        "mira:publications:read",
    ),
    Operation::new::<Record>(
        "mira_code_read",
        "Read one owned code change, its review and publication status.",
        "mira:code:read",
    ),
    Operation::new::<Record>(
        "mira_code_jobs_read",
        "Read one owned code job and its recorded output.",
        "mira:code:read",
    ),
    Operation::new::<Record>(
        "mira_code_jobs_input",
        "Read the name and digest of an owned file eligible for code-job input.",
        "mira:files:read",
    ),
];

async fn require_chat_file(
    tx: &mut turns::Tx<'_>,
    chat: Uuid,
    id: Uuid,
) -> Result<(), Error> {
    let linked:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_messages WHERE conversation_id=$1 AND attachment_ids @> jsonb_build_array($2::uuid::text))").bind(chat).bind(id).fetch_one(&mut **tx).await?;
    if !linked {
        return Err(Error::forbidden(
            "Attach the selected file to this conversation first.",
        ));
    }
    Ok(())
}
struct Collection {
    table: &'static str,
    list_query: &'static str,
    detail_query: &'static str,
}
macro_rules! collection {
    ($table:literal, $projection:literal) => {
        Collection {
            table: $table,
            // One statement, so the cursor record and the page come from the same snapshot.
            list_query: concat!("WITH cursor AS (SELECT created_at,id FROM ", $table,
                " WHERE owner=$1 AND id=$2 AND ($3::uuid IS NULL OR conversation_id=$3))
                SELECT $2::uuid IS NULL OR EXISTS(SELECT FROM cursor),
                    COALESCE((SELECT jsonb_agg(to_jsonb(item)-'listed' ORDER BY item.listed) FROM (SELECT ", $projection,
                ", row_number() OVER (ORDER BY created_at DESC,id DESC) AS listed FROM ", $table,
                " WHERE owner=$1 AND ($2::uuid IS NULL OR (created_at,id)<(SELECT created_at,id FROM cursor))
                  AND ($3::uuid IS NULL OR conversation_id=$3)
                  ORDER BY created_at DESC,id DESC LIMIT 21) item),'[]'::jsonb)"),
            detail_query: concat!("SELECT to_jsonb(item) FROM (SELECT ", $projection, " FROM ", $table,
                " WHERE owner=$1 AND id=$2) item"),
        }
    };
}

pub(super) mod conversation;

impl Collection {
    // Project the dashboard fields explicitly so future private columns stay private.
    fn for_tool(op: &str) -> Option<Self> {
        let collection = match op {
            "mira_code_jobs_list" | "mira_code_jobs_read" => collection!(
                "mira_code_jobs",
                r#"id,  version, content, content_hash AS "contentHash", conversation_id AS "conversationId", task_id AS "taskId", state, phase, cleanup, cancel_requested AS "cancelRequested", exit_code AS "exitCode", stdout, stderr, output, files, message, created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
            ),
            "mira_code_list" | "mira_code_read" => collection!(
                "mira_code_publications",
                r#"id, version, conversation_id AS "conversationId", state, content, content_hash AS "contentHash", phase, branch, commit, number, observation, inspection_requested AS "inspectionRequested", observed_at::text AS "observedAt", message, created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
            ),
            "mira_mail_drafts_list" => collection!(
                "mira_mail_drafts",
                r#"id, inbox_id AS "inboxId", version, state, content, content_hash AS "contentHash", conversation_id AS "conversationId", message, provider_message_id AS "providerMessageId", provider_thread_id AS "providerThreadId", created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
            ),
            "mira_social_list" => collection!(
                "mira_social_drafts",
                r#"id, agent_name AS "agentName", version, state, content, content_hash AS "contentHash", conversation_id AS "conversationId", provider_id AS "providerId", challenge, expires_at::text AS "expiresAt", message, created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
            ),
            "mira_publications_list" => collection!(
                "mira_publications",
                r#"id, account_id AS "accountId", version, state, content, content_hash AS "contentHash", conversation_id AS "conversationId", phase, slug, provider_version_id AS "providerVersionId", message, created_at::text AS "createdAt", updated_at::text AS "updatedAt""#
            ),
            _ => return None,
        };
        Some(collection)
    }
    async fn page(&self, pool: &PgPool, owner: &str, q: Filter) -> Result<Value, Error> {
        // A cursor whose record was deleted would compare against nothing and end the
        // list early. Have the caller start again instead.
        let (known, sqlx::types::Json(rows)): (bool, sqlx::types::Json<Vec<Value>>) =
            sqlx::query_as(self.list_query)
                .bind(owner)
                .bind(q.before)
                .bind(q.conversation_id)
                .fetch_one(pool)
                .await?;
        if !known {
            return Err(Error::conflict(
                "This list changed. Load it again from the start.",
            ));
        }
        let more = rows.len() > 20;
        let mut rows = rows;
        rows.truncate(20);
        let next = rows.last().filter(|_| more).map(|row| &row["id"]);
        Ok(json!({ "rows":rows, "nextCursor":next }))
    }
    async fn one<'e>(
        &self,
        db: impl sqlx::PgExecutor<'e>,
        owner: &str,
        id: Uuid,
    ) -> Result<Value, Error> {
        sqlx::query_scalar(self.detail_query)
            .bind(owner)
            .bind(id)
            .fetch_optional(db)
            .await?
            .ok_or_else(|| {
                Error::missing(match self.table {
                    "mira_code_publications" => "Code proposal not found.",
                    "mira_code_jobs" => "Code job not found.",
                    "mira_mail_drafts" => "Mail draft not found.",
                    "mira_publications" => "Publication not found.",
                    _ => "Moltbook draft not found.",
                })
            })
    }
}
pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_code_history" {
        return history::read(pool, owner, input).await;
    }
    if op == "mira_code_jobs_input" {
        let record: Record = serde_json::from_value(input)?;
        return sqlx::query_scalar("SELECT to_jsonb(f) FROM (SELECT id,name,sha256 FROM mira_attachments WHERE owner=$1 AND id=$2 AND ready_at IS NOT NULL AND deleted_at IS NULL AND bytes BETWEEN 1 AND 1048576) f")
            .bind(owner).bind(record.id).fetch_optional(pool).await?.ok_or_else(||Error::missing("Choose an available file up to 1 MiB."));
    }
    let collection = Collection::for_tool(op)
        .ok_or_else(|| Error::missing("Unknown integration view."))?;
    if op.ends_with("_list") {
        collection
            .page(pool, owner, serde_json::from_value(input)?)
            .await
    } else {
        collection
            .one(pool, owner, serde_json::from_value::<Record>(input)?.id)
            .await
    }
}

async fn require_conversation(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    chat: Option<Uuid>,
) -> Result<(), Error> {
    if let Some(chat) = chat {
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_conversations WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR SHARE")
            .bind(chat).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("Conversation not found."))?;
    }
    Ok(())
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct AttachmentSnapshot {
    pub id: Uuid,
    pub name: String,
    pub media_type: String,
    pub bytes: i32,
    pub sha256: String,
}
impl AttachmentSnapshot {
    async fn load(tx: &mut turns::Tx<'_>, owner: &str, id: Uuid) -> Result<Self, Error> {
        let row=sqlx::query("SELECT id,name,media_type,bytes,sha256 FROM mira_attachments WHERE id=$1 AND owner=$2 AND deleted_at IS NULL AND ready_at IS NOT NULL FOR SHARE")
            .bind(id).bind(owner).fetch_optional(&mut **tx).await?.ok_or_else(||Error::missing("A selected file is no longer available."))?;
        let file = Self {
            id,
            name: row.try_get("name")?,
            media_type: row.try_get("media_type")?,
            bytes: row.try_get("bytes")?,
            sha256: row.try_get("sha256")?,
        };
        if file.bytes < 1
            || file.name.is_empty()
            || file.name.encode_utf16().count() > 200
            || file.media_type.is_empty()
            || file.media_type.encode_utf16().count() > 100
            || !proposals::valid_hash(&file.sha256)
        {
            return Err(Error::bad("Invalid file metadata."));
        }
        Ok(file)
    }
}
