use super::*;

#[derive(Clone, Copy)]
pub(super) enum Editor<'a> {
    Operator,
    Contributor(Option<Uuid>, Option<&'a str>),
    Import(&'a str),
}

fn validate(page: &Save) -> Result<(), Error> {
    let meta = &page.metadata;
    bounded(&page.title, 1, 160)?;
    bounded(&page.content, 1, 500_000)?;
    bounded(&meta.area, 1, 64)?;
    memory::plain(&page.title, &page.content)?;
    memory::plain(&meta.area, &serde_json::to_string(&meta.sources)?)?;
    if meta.links.len() > 64 || meta.sources.len() > 32 {
        return Err(Error::bad("Use at most 64 links and 32 sources."));
    }
    if meta.status == Status::Verified
        && (meta.checked.is_none() || meta.sources.is_empty())
    {
        return Err(Error::bad(
            "Verification needs a check date and supporting evidence.",
        ));
    }
    if meta.checked.is_some_and(|date| {
        date > chrono::Utc::now()
            .date_naive()
            .succ_opt()
            .unwrap_or(NaiveDate::MAX)
    }) {
        return Err(Error::bad("The check date cannot be in the future."));
    }
    for source in &meta.sources {
        bounded(&source.label, 1, 200)?;
        if let Some(claim) = &source.claim {
            bounded(claim, 1, 600)?;
        }
        if let Some(link) = &source.url {
            let clean = bounded(link, 1, 1000)?;
            let local = clean.starts_with('/') && !clean.starts_with("//");
            let public = url::Url::parse(clean).is_ok_and(|url| {
                url.scheme() == "https"
                    && url.has_host()
                    && url.username().is_empty()
                    && url.password().is_none()
            });
            if (!local && !public)
                || clean.contains('\\')
                || clean.chars().any(char::is_control)
                || clean != link
                || url::form_urlencoded::parse(
                    clean.split_once('?').map_or("", |(_, s)| s).as_bytes(),
                )
                .any(|(key, _)| {
                    matches!(
                        key.to_ascii_lowercase().as_str(),
                        "token"
                            | "access_token"
                            | "key"
                            | "api_key"
                            | "signature"
                            | "password"
                            | "x-amz-signature"
                            | "sig"
                    )
                })
            {
                return Err(Error::bad(
                    "Use a dashboard path or an HTTPS source without credentials.",
                ));
            }
        }
    }
    Ok(())
}

/// Apply a bounded edit to the locked revision. Rechecking the assembled text
/// catches invalid data across both edges of the replacement.
fn correct_passage(page: &mut Save, previous: &Article, old: &str) -> Result<(), Error> {
    // Whitespace at the edges is part of the exact match and counts too.
    if old.trim().is_empty() || old.encode_utf16().count() > 8000 {
        return Err(Error::bad("Choose a passage of up to 8000 characters."));
    }
    let existing = &previous.content;
    if page.title != previous.title || page.content == old {
        return Err(Error::bad(
            "Keep the current title and change only the passage.",
        ));
    }
    let at = existing
        .find(old)
        .filter(|&i| existing.rfind(old) == Some(i))
        .ok_or_else(|| {
            Error::conflict("Read this version and replace one unique passage.")
        })?;
    let mut content = existing.clone();
    content.replace_range(at..at + old.len(), &page.content);
    page.content = content;
    if let Some(before) = &previous.metadata {
        for source in &before.sources {
            if !page.metadata.sources.contains(source) {
                page.metadata.sources.push(source.clone());
            }
        }
        for &link in &before.links {
            if !page.metadata.links.contains(&link) {
                page.metadata.links.push(link);
            }
        }
    }
    validate(page)
}

pub(super) async fn save(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    mut q: Save,
    actor: Editor<'_>,
) -> Result<Value, Error> {
    validate(&q)?;
    let reviewed = q.metadata.status == Status::Reviewed;
    if (reviewed || q.metadata.status == Status::Chat)
        && !matches!(actor, Editor::Contributor(Some(_), _))
    {
        return Err(Error::forbidden(
            "This source status requires the original run.",
        ));
    }
    let current = q.current;
    let id = current.map_or_else(Uuid::now_v7, |item| item.id);
    let meta = &q.metadata;
    let (editor, run, origin) = match actor {
        Editor::Operator => ("operator", None, None),
        Editor::Contributor(Some(run), _) => ("agent", Some(run), None),
        Editor::Contributor(None, _) => ("contributor", None, None),
        Editor::Import(key) => ("import", None, Some(key)),
    };
    if !meta.links.is_empty() {
        let found = sqlx::query_scalar::<_, i64>(
            "SELECT count(*) FROM mira_memory
            WHERE owner=$1 AND id=ANY($2) AND id<>$3 AND deleted_at IS NULL
              AND ($4 OR knowledge->>'private'='false')",
        )
        .bind(owner)
        .bind(&meta.links)
        .bind(id)
        .bind(meta.private)
        .fetch_one(&mut **tx)
        .await?;
        if found != meta.links.len() as i64 {
            return Err(Error::bad(
                "Choose distinct, available links with the same access.",
            ));
        }
    }

    let mut shared = !meta.private;
    let version = if let Some(current) = current {
        if matches!(actor, Editor::Contributor(..)) {
            sqlx::query_scalar::<_,Uuid>(
                "SELECT id FROM mira_memory WHERE id=$1 AND owner=$2 AND deleted_at IS NULL
                    AND knowledge->>'private'='false' FOR UPDATE",
            ).bind(id).bind(owner).fetch_optional(&mut **tx).await?
                .ok_or_else(||Error::missing("This page or revision is unavailable."))?;
        }
        memory::snapshot(tx, owner, id, current.version, true).await?;
        let previous = read::view(tx, owner, id, None, None).await?;
        let before = previous
            .metadata
            .as_ref()
            .ok_or_else(|| Error::missing("Page unavailable."))?;
        if matches!(actor, Editor::Contributor(..))
            && (before.private
                || before.kind == Kind::Decision
                || matches!(before.status, Status::Verified | Status::Conflicting)
                || before.kind != meta.kind
                || before.area != meta.area
                || (!reviewed
                    && (before.status != Status::Unverified
                        || previous
                            .origin
                            .as_deref()
                            .is_some_and(|s| s.starts_with("summary/"))))
                || previous.reconcile.is_some())
        {
            return Err(Error::forbidden(
                "This page is protected. Record new evidence on a linked page for review.",
            ));
        }
        if let Editor::Contributor(_, passage) = actor {
            if let Some(old) = passage {
                correct_passage(&mut q, &previous, old)?;
            } else if previous.content.encode_utf16().count() > 32000 {
                return Err(Error::bad(
                    "Use replace to correct a passage in a long page.",
                ));
            }
        }
        let meta = &q.metadata;
        if previous.reconcile != q.reconcile {
            return Err(Error::conflict(
                "The release copy changed. Compare it before saving.",
            ));
        }
        if let Some(doc) = previous.origin.as_deref().and_then(documents::file)
            && (meta.private || meta.kind != doc.kind)
        {
            return Err(Error::bad("Keep a release page in its shared collection."));
        }
        if previous.title == q.title
            && previous.content == q.content
            && (before == meta
                || (reviewed
                    && before.status == Status::Reviewed
                    && before.links == meta.links
                    && before.sources == meta.sources))
            && q.reconcile.is_none()
        {
            // Roll back the speculative snapshot rather than keeping a phantom revision.
            return Err(Error::bad("There are no changes to save."));
        }
        // A retired manual becomes an ordinary editable page only after review.
        let detach = q.reconcile.as_deref() == Some("removed");
        sqlx::query(
            "UPDATE mira_memory SET version=version+1,title=$2,content=$3,knowledge=$4,editor=$5,
                source_run=$6,updated_at=now(),origin=CASE WHEN $8 THEN NULL ELSE origin END,
                upstream=CASE WHEN $8 THEN NULL ELSE coalesce($7,upstream) END WHERE id=$1")
            .bind(id).bind(&q.title).bind(&q.content).bind(json!(meta)).bind(editor)
            .bind(run).bind(q.reconcile).bind(detach).execute(&mut **tx).await?;
        if meta.private && !before.private {
            shared = true;
            // A withdrawn page must have no searchable vectors, including reused passages.
            sqlx::query("DELETE FROM mira_memory_chunks WHERE memory_id=$1")
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
        current.version + 1
    } else {
        if q.reconcile.is_some() {
            return Err(Error::bad("A new page has no release conflict."));
        }
        sqlx::query("INSERT INTO mira_memory(id,owner,title,content,knowledge,editor,source_run,origin)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8)")
            .bind(id).bind(owner).bind(&q.title).bind(&q.content).bind(json!(meta))
            .bind(editor).bind(run).bind(origin).execute(&mut **tx).await?;
        1
    };
    memory::chunks::store(tx, id, owner, version, &q.title, &q.content).await?;
    crate::event(
        tx,
        owner,
        if current.is_none() {
            "knowledge.created"
        } else {
            "knowledge.updated"
        },
        &id.to_string(),
    )
    .await?;
    if shared {
        shared_changed(tx, owner).await?;
    }
    Ok(json!(Record { id }))
}

/// Clients refresh the shared library without learning the ID or revision of a
/// withdrawn page. Private edits never advance the shared cursor.
pub(super) async fn shared_changed(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
) -> Result<(), Error> {
    crate::events::append(tx, owner, "shared_knowledge.changed", "library").await
}

// Only an active run can coalesce its own team's identical findings. A
// write-only MCP client must not be able to probe for existing page IDs.
async fn combine_evidence(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    page: &mut Save,
) -> Result<Option<Uuid>, Error> {
    let meta = &mut page.metadata;
    if page.current.is_some()
        || meta.kind == Kind::Decision
        || !matches!(meta.status, Status::Unverified | Status::Reviewed)
    {
        return Ok(None);
    }
    // Concurrent runs can finish the same work before either sees the other.
    sqlx::query("SELECT pg_advisory_xact_lock(682305,hashtext($1))")
        .bind(owner)
        .execute(&mut **tx)
        .await?;
    let Some(row) = sqlx::query(
        "SELECT id,version,knowledge FROM mira_memory
         WHERE owner=$1 AND editor='agent' AND origin IS NULL AND deleted_at IS NULL
           AND title=$2 AND content=$3 AND knowledge @> $4
         ORDER BY id LIMIT 1 FOR UPDATE",
    )
    .bind(owner)
    .bind(&page.title)
    .bind(&page.content)
    .bind(json!({"private":false,"area":meta.area,"kind":meta.kind,"status":meta.status}))
    .fetch_optional(&mut **tx)
    .await?
    else {
        return Ok(None);
    };
    let id = row.try_get("id")?;
    let mut existing = row
        .try_get::<sqlx::types::Json<Metadata>, _>("knowledge")?
        .0;
    let before = (existing.sources.len(), existing.links.len());
    for source in meta.sources.drain(..) {
        if !existing.sources.contains(&source) {
            existing.sources.push(source);
        }
    }
    for link in meta.links.drain(..) {
        if link != id && !existing.links.contains(&link) {
            existing.links.push(link);
        }
    }
    if before == (existing.sources.len(), existing.links.len()) {
        return Ok(Some(id));
    }
    // The normal edit path validates the combined links, limits and version.
    *meta = existing;
    page.current = Some(Versioned {
        id,
        version: row.try_get("version")?,
    });
    Ok(None)
}

pub(in crate::mira) async fn contribute(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    input: Value,
    run: Option<Uuid>,
) -> Result<Value, Error> {
    let mut q: Contribution = serde_json::from_value(input)?;
    bounded(&q.content, 1, 32000)?;
    if q.replace.is_some() && (!q.reviewed || q.current.is_none()) {
        return Err(Error::bad(
            "Passage edits require a reviewed correction to an existing page.",
        ));
    }
    if let Some(phrase) = &q.decision_text {
        if q.current.is_some()
            || q.kind != Kind::Decision
            || q.reviewed
            || q.conflicting
            || !q.sources.is_empty()
        {
            return Err(Error::bad(
                "Record a new chat decision with an empty sources list.",
            ));
        }
        q.sources
            .push(evidence::decision(tx, owner, run, phrase).await?);
        // Serialize competing decisions from concurrent turns. A repeated
        // choice needs no edit. Different wording needs clarification.
        sqlx::query("SELECT pg_advisory_xact_lock(682305,hashtext($1))")
            .bind(owner)
            .execute(&mut **tx)
            .await?;
        let prior = sqlx::query_as::<_,(Uuid, bool)>(
            "SELECT id,content=$4 AND knowledge->>'status' IN ('verified','chat')
             FROM mira_memory WHERE owner=$1 AND deleted_at IS NULL
               AND knowledge->>'private'='false' AND knowledge->>'kind'='decision'
               AND lower(trim(title))=lower(trim($2)) AND lower(trim(knowledge->>'area'))=lower(trim($3))
             LIMIT 2 FOR UPDATE")
            .bind(owner).bind(&q.title).bind(&q.area).bind(&q.content)
            .fetch_all(&mut **tx).await?;
        match prior.as_slice() {
            [] => (),
            [(id, true)] => return Ok(json!(Record { id: *id })),
            _ => {
                return Err(Error::conflict(
                    "A decision already exists. Check it and ask about any conflict.",
                ));
            }
        }
    }
    if q.sources.is_empty() || q.sources.len() > 16 || q.links.len() > 32 {
        return Err(Error::bad(
            "Include evidence with up to 16 sources and 32 links.",
        ));
    }
    let checked = if q.reviewed {
        Some(evidence::checked(tx, owner, run, &q).await?)
    } else {
        None
    };
    let mut page = Save {
        current: q.current,
        title: q.title,
        content: q.content,
        reconcile: None,
        metadata: Metadata {
            kind: q.kind,
            area: q.area,
            links: q.links,
            sources: q.sources,
            private: false,
            checked,
            status: if q.decision_text.is_some() {
                Status::Chat
            } else if q.reviewed {
                Status::Reviewed
            } else if q.conflicting {
                Status::Conflicting
            } else {
                Status::Unverified
            },
        },
    };
    if run.is_some()
        && let Some(id) = combine_evidence(tx, owner, &mut page).await?
    {
        return Ok(json!(Record { id }));
    }
    if let (Some(run), Some(current)) = (run, page.current) {
        upkeep::check_edit(tx, owner, run, current, q.reviewed).await?;
    }
    save(
        tx,
        owner,
        page,
        Editor::Contributor(run, q.replace.as_deref()),
    )
    .await
}

fn source_key(key: &str) -> Result<String, Error> {
    if key.is_empty()
        || key.len() > 100
        || !key
            .bytes()
            .all(|x| x.is_ascii_alphanumeric() || b".-_".contains(&x))
    {
        return Err(Error::bad(
            "Use a stable summary key with letters, digits, dots, hyphens or underscores.",
        ));
    }
    Ok(format!("summary/{key}"))
}

pub(super) async fn import(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    q: Import,
) -> Result<Value, Error> {
    let origin = source_key(&q.key)?;
    bounded(&q.content, 1, 32000)?;
    if q.sources.is_empty() || q.related.len() > 64 {
        return Err(Error::bad(
            "A summary needs a source and at most 64 related pages.",
        ));
    }
    let related = q
        .related
        .iter()
        .map(|s| {
            if documents::file(s).is_some() {
                Ok(s.clone())
            } else {
                source_key(s)
            }
        })
        .collect::<Result<Vec<_>, _>>()?;
    sqlx::query("SELECT pg_advisory_xact_lock(682304,hashtext($1))")
        .bind(owner)
        .execute(&mut **tx)
        .await?;
    let links=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_memory WHERE owner=$1 AND origin=ANY($2)
            AND deleted_at IS NULL AND ($3 OR knowledge->>'private'='false') ORDER BY origin")
        .bind(owner).bind(&related).bind(q.private).fetch_all(&mut **tx).await?;
    if links.len() != related.len() {
        return Err(Error::bad(
            "Import related pages first and remove duplicate references.",
        ));
    }
    let meta = Metadata {
        kind: q.kind,
        area: q.area,
        links,
        sources: q.sources,
        private: q.private,
        status: Status::Unverified,
        checked: None,
    };
    let existing = sqlx::query_as::<_, (Uuid, bool)>(
        "SELECT id,(deleted_at IS NULL AND title=$3 AND content=$4 AND knowledge=$5)
        FROM mira_memory WHERE owner=$1 AND origin=$2 FOR UPDATE",
    )
    .bind(owner)
    .bind(&origin)
    .bind(&q.title)
    .bind(&q.content)
    .bind(json!(meta))
    .fetch_optional(&mut **tx)
    .await?;
    match existing {
        Some((id, true)) => Ok(json!(Record { id })),
        Some((_, false)) => Err(Error::conflict(
            "A different or archived page already uses this summary key. Review it before importing.",
        )),
        None => {
            save(
                tx,
                owner,
                Save {
                    title: q.title,
                    content: q.content,
                    metadata: meta,
                    current: None,
                    reconcile: None,
                },
                Editor::Import(&origin),
            )
            .await
        }
    }
}

pub(super) async fn restore(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    q: Restore,
) -> Result<Value, Error> {
    let Versioned { id, version } = q.current;
    let old = read::view(tx, owner, id, Some(q.revision), None).await?;
    if let Some(mut metadata) = old.metadata {
        let current = read::view(tx, owner, id, None, None).await?;
        // Restoring content cannot silently change who can see a page.
        let private = current.metadata.is_some_and(|m| m.private);
        if metadata.private && !private {
            return Err(Error::conflict(
                "Set this page to Only me before restoring private content.",
            ));
        }
        metadata.private = private;
        // This is a new operator edit, not a fresh check by the original agent.
        if matches!(metadata.status, Status::Reviewed | Status::Chat) {
            metadata.status = Status::Unverified;
            metadata.checked = None;
        }
        return save(
            tx,
            owner,
            Save {
                current: Some(q.current),
                metadata,
                title: old.title,
                content: old.content,
                reconcile: None,
            },
            Editor::Operator,
        )
        .await;
    }
    memory::write_in(tx,owner,"mira_memory_update",json!({
        "id":id,"version":version,"title":old.title,"content":old.content,"general":old.general,
    })).await
}

pub(super) async fn archive(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    q: Archive,
) -> Result<Value, Error> {
    let Versioned { id, version } = q.current;
    if q.archived {
        memory::snapshot(tx, owner, id, version, true).await?;
    }
    // Preserve authorship across archival and reopening. The audit below
    // records who changed visibility without treating it as an operator edit.
    let row=sqlx::query_as::<_,(String,String,bool)>(
        "UPDATE mira_memory SET deleted_at=CASE WHEN $4 THEN now() ELSE NULL END,
          version=version+1,updated_at=now()
         WHERE owner=$1 AND id=$2 AND version=$3 AND knowledge IS NOT NULL AND upstream IS NULL
           AND (deleted_at IS NULL)=$4 RETURNING title,content,knowledge->>'private'='false'")
        .bind(owner).bind(id).bind(version).bind(q.archived).fetch_optional(&mut **tx).await?
        .ok_or_else(||Error::conflict("The page changed or is managed by a release."))?;
    if q.archived {
        sqlx::query("DELETE FROM mira_memory_chunks WHERE memory_id=$1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
    } else {
        memory::chunks::store(tx, id, owner, version + 1, &row.0, &row.1).await?;
    }
    crate::event(tx, owner, "knowledge.updated", &id.to_string()).await?;
    if row.2 {
        shared_changed(tx, owner).await?;
    }
    Ok(json!(Record { id }))
}
