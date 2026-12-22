//! The operator reviews one released Markdown file. The automation can select
//! the current main commit, never a path, the file bytes or PR metadata.
use super::*;
use automations::events;
use sqlx::PgConnection;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    current: Versioned,
    #[schemars(regex(pattern = r"^[a-f0-9]{64}$"))]
    base: String,
}

pub(super) fn reviewed(page: &Article) -> Option<&'static documents::Document> {
    let doc = page.origin.as_deref().and_then(documents::file)?;
    let meta = page.metadata.as_ref()?;
    (!page.archived
        && !meta.private
        && meta.status == Status::Verified
        && !meta.sources.is_empty()
        && meta.checked.is_some()
        && page.reconcile.is_none()
        && page.incoming.as_deref() == Some(doc.content)
        && page.content != doc.content
        && page.content.len() <= improvements::POLICY.maximum_file_bytes)
        .then_some(doc)
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Progress {
    event: Uuid,
    conversation: Option<Uuid>,
    number: Option<i32>,
    state: String,
    active: bool,
    retry: bool,
}

pub(super) async fn progress(
    db: &mut PgConnection,
    owner: &str,
    version: &str,
) -> Result<Option<Progress>, Error> {
    let attempt=sqlx::query_as::<_,(Uuid,Option<Uuid>,Option<i32>,String,bool)>(
        "SELECT e.id,c.id,p.number,
            coalesce(i.state,CASE WHEN r.state IN ('queued','running') THEN 'reviewing'
               WHEN d.state='pending' AND e.created_at>clock_timestamp()-interval '24 hours' THEN 'waiting'
               ELSE 'stopped' END),
            coalesce(r.state IN ('queued','running'),false)
         FROM mira_events e JOIN mira_event_deliveries d ON d.event_id=e.id
         LEFT JOIN mira_runs r ON r.id=d.run_id AND r.owner=e.owner
         LEFT JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=e.owner AND c.deleted_at IS NULL
         LEFT JOIN mira_improvements i ON i.run_id=r.id AND i.owner=e.owner
         LEFT JOIN mira_code_publications p ON p.id=i.id AND p.owner=e.owner
         WHERE e.owner=$1 AND e.kind='documentation_approved' AND e.source_key=$2||':'||e.id::text
         ORDER BY e.created_at DESC,e.id DESC LIMIT 1")
        .bind(owner).bind(version).fetch_optional(db).await?;
    Ok(
        attempt.map(|(event, conversation, number, state, running)| {
            let active = running
                || matches!(
                    state.as_str(),
                    "waiting" | "reviewing" | "queued" | "checking" | "publishing"
                );
            let retry = !active
                && number.is_none()
                && matches!(state.as_str(), "failed" | "cancelled" | "stopped");
            Progress {
                event,
                conversation,
                number,
                state,
                active,
                retry,
            }
        }),
    )
}

pub(super) async fn request(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    q: Request,
) -> Result<Value, Error> {
    lock_controls(tx, owner).await?;
    let Versioned { id, version } = q.current;
    let locked = sqlx::query_scalar::<_,Uuid>(
        "SELECT id FROM mira_memory WHERE owner=$1 AND id=$2 AND version=$3 AND upstream=$4 AND deleted_at IS NULL FOR UPDATE")
        .bind(owner).bind(id).bind(version).bind(&q.base).fetch_optional(&mut **tx).await?;
    let changed = || {
        Error::conflict("Review the current verified release page and its changes first.")
    };
    locked.ok_or_else(changed)?;
    let page = read::view(tx, owner, id, None, None).await?;
    let doc = reviewed(&page)
        .filter(|doc| doc.digest == q.base)
        .ok_or_else(changed)?;
    let key = format!("{id}:{version}:{}", doc.digest);
    if let Some(previous) = progress(tx, owner, &key).await?
        && !previous.retry
    {
        return Ok(json!(Record { id: previous.event }));
    }
    let event = events::documentation_event(tx, owner, doc.path, &key).await?;
    crate::event(tx, owner, "knowledge.proposed", &id.to_string()).await?;
    Ok(json!(Record { id: event }))
}

pub(in crate::mira) struct Edit {
    pub doc: &'static documents::Document,
    pub content: String,
}

/// The same approval must still identify the current file at dispatch,
/// submission, check and publication. A later edit needs a fresh review.
pub(in crate::mira) async fn current(
    db: &mut PgConnection,
    owner: &str,
    event: Uuid,
) -> Result<Option<Edit>, Error> {
    let row = sqlx::query_as::<_,(Uuid,i32,String)>(
        "SELECT m.id,m.version,m.upstream FROM mira_events e
         JOIN mira_event_deliveries d ON d.event_id=e.id
         JOIN mira_automations a ON a.owner=e.owner AND a.id=d.automation_id
         JOIN mira_improvement_grants g ON g.owner=e.owner AND g.automation_id=a.id AND g.enabled
           AND g.automation_version=a.version AND g.updated_at<=e.created_at
         JOIN mira_memory m ON m.owner=e.owner AND m.origin=e.reference
         WHERE e.owner=$1 AND e.id=$2 AND e.kind='documentation_approved' AND d.state<>'skipped'
           AND e.created_at BETWEEN clock_timestamp()-interval '24 hours' AND clock_timestamp()
           AND a.kind='improvement' AND a.deleted_at IS NULL AND a.schedule->>'event'=e.kind
           AND m.deleted_at IS NULL AND m.knowledge->>'private'='false'
           AND e.source_key=m.id::text||':'||m.version::text||':'||m.upstream||':'||e.id::text")
        .bind(owner).bind(event).fetch_optional(&mut *db).await?;
    let Some((id, version, base)) = row else {
        return Ok(None);
    };
    let page = read::view(db, owner, id, None, None).await?;
    Ok(reviewed(&page)
        .filter(|doc| page.version == version && doc.digest == base)
        .map(|doc| Edit {
            doc,
            content: page.content,
        }))
}
