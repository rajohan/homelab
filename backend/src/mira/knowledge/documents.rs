//! Only tracked, explicitly selected documentation is included in a release.
//! Nothing is read from the operator's checkout or a local conversation log.
use super::*;
use std::{collections::BTreeMap, sync::LazyLock};

pub(in crate::mira) struct Document {
    pub(in crate::mira) path: &'static str,
    pub(super) content: &'static str,
    pub(in crate::mira) digest: String,
    area: &'static str,
    pub(super) kind: Kind,
}

macro_rules! documents {
    ($(($name:literal, $area:literal, $kind:ident)),+ $(,)?) => {
        vec![$({
            let content=include_str!(concat!("../../../../docs/",$name));
            Document {path:concat!("docs/",$name),content,digest:digest(content),area:$area,kind:Kind::$kind}
        }),+]
    };
}

static DOCS: LazyLock<Vec<Document>> = LazyLock::new(|| {
    documents![
        ("applications.md", "Applications", Runbook),
        ("architecture.md", "Homelab", Documentation),
        ("dependencies.md", "Releases", Documentation),
        ("edge-security.md", "Infrastructure", Runbook),
        ("editor-sync.md", "Computers", Runbook),
        ("foundation-configuration.md", "Homelab", Documentation),
        ("host-recovery.md", "Recovery", Runbook),
        ("identity-operations.md", "Auth", Runbook),
        ("identity-security.md", "Auth", Documentation),
        ("infrastructure.md", "Infrastructure", Documentation),
        ("knowledge.md", "Homelab", Documentation),
        ("maintenance.md", "Infrastructure", Runbook),
        ("mira-agentmail.md", "Mail", Documentation),
        ("mira-browser.md", "Agents", Documentation),
        ("mira-chat.md", "Agents", Documentation),
        ("mira-computer.md", "Computers", Documentation),
        ("mira-github.md", "Development", Documentation),
        ("mira-improvements.md", "Development", Documentation),
        ("mira-operations.md", "Agents", Runbook),
        ("mira-permissions.md", "Agents", Documentation),
        ("mira-runtime.md", "Agents", Documentation),
        ("mira-skills.md", "Agents", Documentation),
        ("mira-tasks.md", "Agents", Documentation),
        ("mira.md", "Agents", Documentation),
        ("monitoring-operations.md", "Monitoring", Runbook),
        ("notifications.md", "Dashboard", Documentation),
        ("operations.md", "Dashboard", Runbook),
        ("release-deployment.md", "Releases", Runbook),
        ("releases.md", "Releases", Documentation),
        ("services.md", "Applications", Documentation),
        ("stack-publication.md", "Applications", Runbook),
        ("terminal.md", "Infrastructure", Runbook),
        ("tools.md", "Applications", Documentation),
        ("update-management.md", "Updates", Runbook),
        ("windows-setup.md", "Computers", Runbook),
    ]
});

pub(super) fn digest(content: &str) -> String {
    crate::ops::sha256(content.as_bytes())
}

pub(in crate::mira) fn file(path: &str) -> Option<&'static Document> {
    DOCS.iter().find(|doc| doc.path == path)
}

/// Compare release pages before choosing work, including removed manuals.
pub(super) fn revisions() -> BTreeMap<&'static str, &'static str> {
    DOCS.iter()
        .map(|doc| (doc.path, doc.digest.as_str()))
        .collect()
}

impl Document {
    fn title(&self) -> &'static str {
        self.content
            .lines()
            .next()
            .and_then(|line| line.strip_prefix("# "))
            .unwrap_or(self.path)
    }

    fn links(&self, content: &str, ids: &BTreeMap<String, Uuid>) -> Vec<Uuid> {
        static LINK: LazyLock<regex::Regex> = LazyLock::new(|| {
            regex::Regex::new(
                r"\]\((?:\./|(?:\.\./)?docs/)?([a-z0-9.-]+\.md)(?:#[^)\s]*)?\)",
            )
            .expect("Markdown link pattern")
        });
        let mut links = Vec::new();
        for entry in LINK.captures_iter(content) {
            let path = format!("docs/{}", &entry[1]);
            if path != self.path
                && let Some(id) = ids.get(&path)
                && !links.contains(id)
            {
                links.push(*id);
            }
        }
        links
    }
}

/// Seed and refresh released references in one owner transaction. Existing wiki
/// text wins when Git and the operator have both edited it. A conflicting digest
/// is reported until the operator compares the two and explicitly reconciles.
pub(in crate::mira) async fn prepare(pool: &PgPool, owner: &str) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(682304,hashtext($1))")
        .bind(owner)
        .execute(&mut *tx)
        .await?;
    let records=sqlx::query_as::<_,(String,Uuid,Option<String>)>(
        "SELECT origin,id,upstream FROM mira_memory WHERE owner=$1 AND origin LIKE 'docs/%' ORDER BY origin")
        .bind(owner).fetch_all(&mut *tx).await?;
    let mut ids: BTreeMap<_, _> = records
        .iter()
        .map(|(path, id, _)| (path.clone(), *id))
        .collect();
    let mut pending = Vec::new();
    for doc in DOCS.iter() {
        if let Some((_, id, base)) = records.iter().find(|(path, _, _)| path == doc.path)
        {
            if base.as_deref() != Some(&doc.digest) {
                pending.push((doc, *id, true));
            }
        } else {
            let id = Uuid::now_v7();
            ids.insert(doc.path.to_owned(), id);
            pending.push((doc, id, false));
        }
    }
    let mut changed = None;
    for (doc, id, existing) in pending {
        memory::plain(doc.title(), doc.content)?;
        let mut meta = Metadata {
            area: doc.area.into(),
            kind: doc.kind,
            status: Status::Unverified,
            checked: None,
            private: false,
            sources: Vec::new(),
            links: doc.links(doc.content, &ids),
        };
        let mut title = doc.title().to_owned();
        let version = if existing {
            let row = sqlx::query(
                "SELECT title,content,upstream,version,knowledge FROM mira_memory
                 WHERE id=$1 AND owner=$2 AND deleted_at IS NULL FOR UPDATE",
            )
            .bind(id)
            .bind(owner)
            .fetch_optional(&mut *tx)
            .await?;
            let Some(row) = row else {
                continue;
            };
            let current: String = row.try_get("content")?;
            let upstream: Option<String> = row.try_get("upstream")?;
            let version: i32 = row.try_get("version")?;
            if current == doc.content {
                // A PR landed the exact edit. Keep its attribution and vectors.
                sqlx::query("UPDATE mira_memory SET upstream=$2 WHERE id=$1")
                    .bind(id)
                    .bind(&doc.digest)
                    .execute(&mut *tx)
                    .await?;
                continue;
            }
            if upstream != Some(digest(&current)) {
                continue;
            }
            let previous = row
                .try_get::<sqlx::types::Json<Metadata>, _>("knowledge")?
                .0;
            if previous.private {
                continue;
            }
            // Manual titles and links belong to the operator. Regenerate only
            // the links that can be traced to the previous release text.
            let prior_title: String = row.try_get("title")?;
            if current
                .lines()
                .next()
                .and_then(|line| line.strip_prefix("# "))
                != Some(&prior_title)
            {
                title = prior_title;
            }
            let generated = doc.links(&current, &ids);
            meta.area = previous.area;
            meta.sources = previous.sources;
            for link in previous.links {
                if !meta.links.contains(&link)
                    && !generated.contains(&link)
                    && meta.links.len() < 64
                {
                    meta.links.push(link);
                }
            }
            memory::snapshot(&mut tx, owner, id, version, true).await?;
            sqlx::query("UPDATE mira_memory SET title=$2,content=$3,knowledge=$4,upstream=$5,
                 editor='release',source_run=NULL,version=version+1,updated_at=now() WHERE id=$1")
                .bind(id).bind(&title).bind(doc.content).bind(json!(meta)).bind(&doc.digest)
                .execute(&mut *tx).await?;
            version + 1
        } else {
            sqlx::query("INSERT INTO mira_memory(id,owner,title,content,knowledge,origin,upstream,editor)
                VALUES ($1,$2,$3,$4,$5,$6,$7,'release')")
                .bind(id).bind(owner).bind(&title).bind(doc.content).bind(json!(meta))
                .bind(doc.path).bind(&doc.digest).execute(&mut *tx).await?;
            1
        };
        memory::chunks::store(&mut tx, id, owner, version, &title, doc.content).await?;
        changed = Some(id);
    }
    if let Some(id) = changed {
        crate::event_as(
            &mut tx,
            owner,
            "system:knowledge",
            "knowledge.updated",
            &id.to_string(),
        )
        .await?;
        super::write::shared_changed(&mut tx, owner).await?;
    }
    tx.commit().await?;
    Ok(())
}
