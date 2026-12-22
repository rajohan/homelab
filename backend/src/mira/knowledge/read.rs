use super::*;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Entry {
    id: Uuid,
    title: String,
    version: i32,
    updated_at: String,
    editor: String,
    general: bool,
    origin: Option<String>,
    kind: Option<Kind>,
    area: Option<String>,
    status: Option<Status>,
    checked: Option<NaiveDate>,
    private: bool,
    sources: i32,
    links: Vec<Uuid>,
    has_history: bool,
    /// A changed upstream document needs reconciliation before the next edit.
    conflict: bool,
    /// This version differs from its source in the current release.
    modified: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Article {
    pub(super) id: Uuid,
    pub(super) archived: bool,
    pub(super) version: i32,
    pub(super) title: String,
    pub(super) content: String,
    pub(super) general: bool,
    pub(super) metadata: Option<Metadata>,
    pub(super) origin: Option<String>,
    updated_at: String,
    editor: String,
    source_run: Option<Uuid>,
    next_offset: Option<usize>,
    /// The competing file and its exact digest. Only sent to the operator.
    pub(super) incoming: Option<String>,
    pub(super) reconcile: Option<String>,
    /// Exact digest for a new operator-approved documentation request.
    pub(super) publication_base: Option<String>,
    pub(super) publication: Option<publication::Progress>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Revision {
    version: i32,
    title: String,
    editor: String,
    updated_at: String,
    source_run: Option<Uuid>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct History {
    rows: Vec<Revision>,
    next_cursor: Option<i32>,
}

/// Supply only versioned pointers to an existing daily upkeep run. No copied
/// article content, new schedule or cursor survives an access change.
/// Only operator and release sources can be scheduled for automatic reading.
pub(in crate::mira) async fn upkeep_pages(
    pool: &PgPool,
    run: &authority::RunPrincipal,
    day: NaiveDate,
) -> Result<Vec<Value>, Error> {
    if !run.allows(CONTRIBUTE) || !run.allows("mira_knowledge_read") {
        return Ok(Vec::new());
    }
    // Advance by three positions per day. For a stable list, any consecutive
    // ceil(count / 3) daily runs cover every eligible page at least once.
    Ok(sqlx::query_scalar(
        "SELECT jsonb_build_object('id',m.id,'version',m.version)
         FROM mira_memory m WHERE m.owner=$1 AND m.deleted_at IS NULL
           AND m.knowledge->>'private'='false' AND m.knowledge->>'kind'<>'decision'
           AND m.editor IN ('operator','release','import')
           AND EXISTS (SELECT FROM mira_runs r
             JOIN mira_automations a ON a.id=r.automation_id AND a.owner=r.owner
             WHERE r.id=$2 AND r.owner=m.owner AND r.automation_kind='memory'
               AND a.kind='memory' AND a.deleted_at IS NULL AND a.schedule->>'kind'='daily'
               AND NOT EXISTS (SELECT FROM mira_event_deliveries d WHERE d.run_id=r.id))
         ORDER BY (row_number() OVER (ORDER BY m.id) + 3 * ($3::date - date '2000-01-01'))
                  % count(*) OVER ()
         LIMIT 3",
    )
    .bind(run.owner())
    .bind(run.id())
    .bind(day)
    .fetch_all(pool)
    .await?)
}

pub(super) async fn list(
    pool: &PgPool,
    owner: &str,
    q: List,
    operator: bool,
) -> Result<Value, Error> {
    let size = if operator { 100 } else { 12 };
    // An agent must not learn the ID of a page which subsequently became private.
    let rows=sqlx::query(
        "SELECT id,title,version,updated_at::text AS updated,editor,general,origin,upstream,
            ($3 AND EXISTS (SELECT FROM mira_memory_versions WHERE memory_id=m.id)) AS has_history,
            knowledge->>'kind' AS kind,knowledge->>'area' AS area,knowledge->>'status' AS status,
            knowledge->>'checked' AS checked,coalesce((knowledge->>'private')::boolean,false) AS private,
            coalesce(jsonb_array_length(knowledge->'sources'),0) AS sources,
            ARRAY(SELECT l.value::uuid FROM jsonb_array_elements_text(m.knowledge->'links') l
              WHERE $3 OR EXISTS (SELECT FROM mira_memory p WHERE p.id=l.value::uuid AND p.owner=m.owner
                AND p.deleted_at IS NULL AND p.knowledge->>'private'='false')) AS links,
            CASE WHEN upstream IS NOT NULL THEN encode(sha256(convert_to(content,'UTF8')),'hex') END AS digest
         FROM mira_memory m WHERE owner=$1 AND ($2::uuid IS NULL OR id<$2)
            AND ($3 OR knowledge->>'private'='false')
            AND (deleted_at IS NOT NULL)=$4 AND (deleted_at IS NULL OR knowledge IS NOT NULL)
         ORDER BY id DESC LIMIT $5")
        .bind(owner).bind(q.before).bind(operator).bind(operator&&q.archived).bind(size+1).fetch_all(pool).await?;
    let entries = rows
        .into_iter()
        .map(|row| {
            let origin: Option<String> = row.try_get("origin")?;
            let upstream: Option<String> = row.try_get("upstream")?;
            let digest: Option<String> = row.try_get("digest")?;
            let shipped = origin.as_deref().and_then(documents::file);
            let conflict = upstream.as_deref().is_some_and(|base| {
                shipped.map_or("removed", |file| file.digest.as_str()) != base
            });
            let modified = upstream.is_some() && digest != upstream;
            let kind = serde_json::from_value::<Option<Kind>>(json!(
                row.try_get::<Option<String>, _>("kind")?
            ))?;
            let checked = serde_json::from_value(json!(
                row.try_get::<Option<String>, _>("checked")?
            ))?;
            let status = serde_json::from_value::<Option<Status>>(json!(
                row.try_get::<Option<String>, _>("status")?
            ))?;
            let status = if conflict {
                Some(Status::Conflicting)
            } else {
                status
            };
            Ok(sqlx::types::Json(Entry {
                id: row.try_get("id")?,
                title: row.try_get("title")?,
                version: row.try_get("version")?,
                updated_at: row.try_get("updated")?,
                editor: row.try_get("editor")?,
                general: row.try_get("general")?,
                kind,
                area: row.try_get("area")?,
                status,
                checked,
                private: row.try_get("private")?,
                sources: row.try_get("sources")?,
                links: row.try_get("links")?,
                origin,
                has_history: row.try_get("has_history")?,
                conflict,
                modified,
            }))
        })
        .collect::<Result<Vec<_>, Error>>()?;
    Ok(output::Page::from_rows(entries, size as usize, |entry| {
        entry.id
    }))
}

pub(super) async fn view(
    db: &mut sqlx::PgConnection,
    owner: &str,
    id: Uuid,
    revision: Option<i32>,
    external: Option<Read>,
) -> Result<Article, Error> {
    // History and private pages are never served by the shared reader.
    let row=sqlx::query(
        "SELECT m.id,m.origin,m.upstream,(m.deleted_at IS NOT NULL) AS archived,
            d.version,d.title,d.content,d.general,d.knowledge,
            d.updated_at::text AS updated,d.editor,d.source_run,
            ARRAY(SELECT p.id FROM jsonb_array_elements_text(d.knowledge->'links') l
                JOIN mira_memory p ON p.id=l.value::uuid AND p.owner=m.owner
                WHERE p.knowledge->>'private'='false' AND p.deleted_at IS NULL) AS visible
         FROM mira_memory m CROSS JOIN LATERAL (
             SELECT m.version,m.title,m.content,m.general,m.knowledge,m.updated_at,m.editor,m.source_run WHERE $3::int IS NULL
             UNION ALL
             SELECT v.version,v.title,v.content,v.general,v.knowledge,v.updated_at,v.editor,v.source_run
             FROM mira_memory_versions v WHERE v.memory_id=m.id AND v.version=$3 AND NOT $4
         ) d WHERE m.owner=$1 AND m.id=$2 AND (m.deleted_at IS NULL OR (NOT $4 AND m.knowledge IS NOT NULL))
           AND (NOT $4 OR m.knowledge->>'private'='false')")
        .bind(owner).bind(id).bind(revision).bind(external.is_some()).fetch_optional(db).await?
        .ok_or_else(||Error::missing("This page or revision is unavailable."))?;
    let version = row.try_get("version")?;
    let origin: Option<String> = row.try_get("origin")?;
    let upstream: Option<String> = row.try_get("upstream")?;
    let mut content: String = row.try_get("content")?;
    let mut metadata = row
        .try_get::<Option<sqlx::types::Json<Metadata>>, _>("knowledge")?
        .map(|meta| meta.0);
    let mut next_offset = None;
    let mut incoming = None;
    let mut reconcile = None;
    let mut source_run = row.try_get("source_run")?;
    if let Some(q) = external {
        if q.version.is_some_and(|v| v != version)
            || (q.offset != 0 && q.version.is_none())
        {
            return Err(Error::conflict("Read the current page from the beginning."));
        }
        let part = TextPage::read(&content, q.offset, 8000)
            .ok_or_else(|| Error::bad("Invalid page offset."))?;
        next_offset = part.next;
        content = part.text.to_owned();
        source_run = None;
        if let Some(meta) = metadata.as_mut() {
            meta.links = row.try_get("visible")?;
        }
    }
    if let Some(base) = upstream {
        let file = origin.as_deref().and_then(documents::file);
        if file.map_or("removed", |doc| doc.digest.as_str()) != base {
            if external.is_some() {
                if let Some(meta) = metadata.as_mut() {
                    meta.status = Status::Conflicting;
                }
            } else if revision.is_none() {
                incoming = file.map(|doc| doc.content.to_owned());
                reconcile =
                    Some(file.map_or("removed", |doc| doc.digest.as_str()).to_owned());
            }
        } else if external.is_none() && revision.is_none() {
            // Let the operator review exactly what changed before publication.
            incoming = file
                .filter(|doc| doc.content != content)
                .map(|doc| doc.content.to_owned());
        }
    }
    let mut page = Article {
        id,
        archived: row.try_get("archived")?,
        version,
        title: row.try_get("title")?,
        content,
        general: row.try_get("general")?,
        metadata,
        origin,
        updated_at: row.try_get("updated")?,
        editor: row.try_get("editor")?,
        source_run,
        next_offset,
        incoming,
        reconcile,
        publication_base: None,
        publication: None,
    };
    if external.is_none() && revision.is_none() {
        page.publication_base =
            publication::reviewed(&page).map(|doc| doc.digest.clone());
    }
    Ok(page)
}

pub(super) async fn history(
    pool: &PgPool,
    owner: &str,
    q: Revisions,
) -> Result<Value, Error> {
    let mut rows=sqlx::query_scalar::<_,sqlx::types::Json<Revision>>(
        r#"SELECT to_jsonb(v) FROM (
            SELECT h.version,h.title,h.updated_at::text AS "updatedAt",h.editor,h.source_run AS "sourceRun"
            FROM mira_memory_versions h JOIN mira_memory m ON m.id=h.memory_id
            WHERE m.owner=$1 AND m.id=$2 AND (m.deleted_at IS NULL OR m.knowledge IS NOT NULL)
              AND ($3::int IS NULL OR h.version<$3) ORDER BY h.version DESC LIMIT 31
        ) v"#)
        .bind(owner).bind(q.id).bind(q.before).fetch_all(pool).await?;
    let next_cursor = (rows.len() > 30).then(|| rows[29].version);
    rows.truncate(30);
    Ok(json!(History {
        rows: rows.into_iter().map(|r| r.0).collect(),
        next_cursor
    }))
}
