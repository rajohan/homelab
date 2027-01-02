use super::*;

pub(super) mod chunks;
mod embed;
mod search;

pub(crate) use embed::index;
pub(crate) use search::context;
pub(super) use search::{Found, Matches, lookup};

const READ: &str = "mira:memory:read";
const WRITE: &str = "mira:memory:write";

#[derive(Deserialize, serde::Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Memory {
    id: Uuid,
    title: String,
    content: String,
    /// Prioritized within the shared character budget for standing preferences.
    general: bool,
    version: i32,
    updated_at: String,
    /// When it was deleted. A deleted memory can be restored for 30 days.
    deleted_at: Option<String>,
}
pub(super) const OPS: &[Operation] = &[
    Operation::new::<List>(
        "mira_memory_list",
        "Page through the owner's saved memory, newest first.",
        READ,
    ),
    Operation::new::<search::Find>(
        "mira_memory_search",
        "Find saved memories that match a request, by meaning and by word.",
        READ,
    ),
    Operation::new::<Create>("mira_memory_create", "Save an explicit memory.", WRITE),
    Operation::new::<Update>(
        "mira_memory_update",
        "Update a particular version of a saved memory.",
        WRITE,
    ),
    Operation::new::<Versioned>(
        "mira_memory_delete",
        "Delete a particular version of a saved memory.",
        "mira:memory:delete",
    ),
    Operation::new::<Versioned>(
        "mira_memory_restore",
        "Restore a particular version of a deleted memory.",
        WRITE,
    ),
];

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct List {
    before: Option<Uuid>,
    #[serde(default)]
    #[schemars(length(max = 160))]
    search: String,
    /// List the deleted memories that can still be restored instead.
    #[serde(default)]
    deleted: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Create {
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
    /// Prioritize this as a standing preference. Leave out for ordinary memories.
    #[serde(default)]
    general: bool,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Update {
    id: Uuid,
    #[schemars(range(min = 1))]
    version: i32,
    #[schemars(length(min = 1, max = 160))]
    title: String,
    #[schemars(length(max = 32000))]
    content: String,
    /// Whether to prioritize it as a standing preference. Omit to keep the current choice.
    general: Option<bool>,
}

/// Days a deleted memory can still be restored.
const KEPT: i32 = 30;

// Credentials in the forms they are issued in. A memory is attached to later runs and
// sent to the embedding service, so it must never hold one.
static SECRET: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(concat!(
        r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
        r"|\bsk-[A-Za-z0-9_-]{20,}",
        r"|\bgh[pousr]_[A-Za-z0-9]{30,}",
        r"|\bgithub_pat_[A-Za-z0-9_]{30,}",
        r"|\bxox[abprs]-[A-Za-z0-9-]{10,}",
        r"|\bAKIA[0-9A-Z]{16}\b",
        r"|\bdp\.(st|pt|ct|sa)\.[A-Za-z0-9._-]{20,}",
        r"|\beyJ[A-Za-z0-9_-]{10,}\.eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    ))
    .expect("The credential pattern is valid.")
});

pub(super) fn plain(title: &str, content: &str) -> Result<(), Error> {
    if SECRET.is_match(title) || SECRET.is_match(content) {
        return Err(Error::bad(
            "This text holds what looks like a credential. A memory cannot hold secrets; describe where the credential is kept instead.",
        ));
    }
    Ok(())
}

/// Removes the memories that were deleted more than `KEPT` days ago.
///
/// @param pool Database to remove them from.
pub(crate) async fn purge(pool: &PgPool) -> Result<(), Error> {
    sqlx::query(
        "DELETE FROM mira_memory WHERE knowledge IS NULL AND deleted_at < now() - make_interval(days => $1)",
    )
    .bind(KEPT)
    .execute(pool)
    .await?;
    Ok(())
}

pub(super) async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    if op == "mira_memory_search" {
        return search::find(pool, owner, input).await;
    }
    if op == "mira_memory_list" {
        let q: List = serde_json::from_value(input)?;
        let rows = sqlx::query_scalar::<_, sqlx::types::Json<Memory>>(
            r#"
            SELECT to_jsonb(m) FROM (
                SELECT id,title,content,general,version,updated_at::text AS "updatedAt",
                    deleted_at::text AS "deletedAt"
                FROM mira_memory WHERE owner=$1 AND knowledge IS NULL AND ($2::uuid IS NULL OR id < $2)
                    AND (deleted_at IS NOT NULL) = $4
                AND (deleted_at IS NULL OR deleted_at >= now() - make_interval(days => $5))
                    AND (strpos(lower(title || ' ' || content), lower($3)) > 0
                        OR to_tsvector('simple', title || ' ' || content)
                            @@ plainto_tsquery('simple', $3)
                        OR to_tsvector('norwegian', title || ' ' || content)
                            @@ plainto_tsquery('norwegian', $3)
                        OR to_tsvector('english', title || ' ' || content)
                            @@ plainto_tsquery('english', $3))
                ORDER BY id DESC LIMIT 31
            ) m"#,
        )
        .bind(owner)
        .bind(q.before)
        .bind(bounded(&q.search, 0, 160)?)
        .bind(q.deleted)
        .bind(KEPT)
        .fetch_all(pool)
        .await?;
        return Ok(output::Page::from_rows(rows, 30, |m| m.id));
    }
    let mut tx = pool.begin().await?;
    let result = write_in(&mut tx, owner, op, input).await?;
    tx.commit().await?;
    Ok(result)
}

pub(super) async fn write_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let (id, event, value) = match op {
        "mira_memory_create" => {
            let q: Create = serde_json::from_value(input)?;
            let id = Uuid::now_v7();
            let (title, content) =
                (bounded(&q.title, 1, 160)?, bounded(&q.content, 0, 32000)?);
            plain(title, content)?;
            sqlx::query(
                "INSERT INTO mira_memory (id,owner,title,content,general) VALUES($1,$2,$3,$4,$5)",
            )
            .bind(id)
            .bind(owner)
            .bind(title)
            .bind(content)
            .bind(q.general)
            .execute(&mut **tx)
            .await?;
            chunks::store(tx, id, owner, 1, title, content).await?;
            (id, "memory.created", json!(Record { id }))
        }
        "mira_memory_update" => {
            let q: Update = serde_json::from_value(input)?;
            let (title, content) =
                (bounded(&q.title, 1, 160)?, bounded(&q.content, 0, 32000)?);
            plain(title, content)?;
            snapshot(tx, owner, q.id, q.version, false).await?;
            let version = sqlx::query_scalar::<_, i32>(
                "UPDATE mira_memory SET title=$4,content=$5,general=COALESCE($6,general),
                     version=version+1,updated_at=now(),editor='operator',source_run=NULL
                 WHERE id=$1 AND owner=$2 AND knowledge IS NULL AND version=$3 AND deleted_at IS NULL
                 RETURNING version",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .bind(title)
            .bind(content)
            .bind(q.general)
            .fetch_optional(&mut **tx)
            .await?;
            let Some(version) = version else {
                return require_changed(0).map(|()| Value::Null);
            };
            chunks::store(tx, q.id, owner, version, title, content).await?;
            (q.id, "memory.updated", json!(Record { id: q.id }))
        }
        "mira_memory_delete" => {
            let q: Versioned = serde_json::from_value(input)?;
            snapshot(tx, owner, q.id, q.version, false).await?;
            // The passages go at once, so a deleted memory is never found or attached.
            let result = sqlx::query(
                "UPDATE mira_memory SET deleted_at=now(),version=version+1
                 WHERE id=$1 AND owner=$2 AND knowledge IS NULL AND version=$3 AND deleted_at IS NULL",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .execute(&mut **tx)
            .await?;
            require_changed(result.rows_affected())?;
            sqlx::query("DELETE FROM mira_memory_chunks WHERE memory_id=$1")
                .bind(q.id)
                .execute(&mut **tx)
                .await?;
            (q.id, "memory.deleted", Value::Null)
        }
        "mira_memory_restore" => {
            let q: Versioned = serde_json::from_value(input)?;
            let row = sqlx::query_as::<_, (i32, String, String)>(
                "UPDATE mira_memory SET deleted_at=NULL,version=version+1
                 WHERE id=$1 AND owner=$2 AND knowledge IS NULL AND version=$3 AND deleted_at >= now() - make_interval(days => $4)
                 RETURNING version,title,content",
            )
            .bind(q.id)
            .bind(owner)
            .bind(q.version)
            .bind(KEPT)
            .fetch_optional(&mut **tx)
            .await?;
            let Some((version, title, content)) = row else {
                return require_changed(0).map(|()| Value::Null);
            };
            chunks::store(tx, q.id, owner, version, &title, &content).await?;
            (q.id, "memory.restored", json!(Record { id: q.id }))
        }
        _ => return Err(Error::missing("Unknown memory operation.")),
    };
    crate::event(tx, owner, event, &id.to_string()).await?;
    Ok(value)
}

pub(super) async fn snapshot(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    owner: &str,
    id: Uuid,
    version: i32,
    page: bool,
) -> Result<(), Error> {
    // Check the version while locking the parent before copying it. A competing
    // writer gets the normal stale version error, not a history key collision.
    let saved=sqlx::query(
        "INSERT INTO mira_memory_versions
            (memory_id,version,title,content,general,knowledge,editor,updated_at,source_run)
         SELECT id,version,title,content,general,knowledge,editor,updated_at,source_run
         FROM mira_memory WHERE id=$1 AND owner=$2 AND version=$3 AND deleted_at IS NULL
            AND (knowledge IS NOT NULL)=$4 FOR UPDATE")
        .bind(id).bind(owner).bind(version).bind(page).execute(&mut **tx).await?;
    require_changed(saved.rows_affected())?;
    // Always keep the original, the last 100 revisions and all recent changes.
    sqlx::query(
        "DELETE FROM mira_memory_versions WHERE memory_id=$1 AND version>1
        AND version<=$2-100 AND updated_at<now()-interval '90 days'",
    )
    .bind(id)
    .bind(version)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
