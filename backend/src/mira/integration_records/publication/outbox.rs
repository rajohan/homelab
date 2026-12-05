//! Durable admission for one website publication. A lost write is never replayed.
use super::*;
use crate::{
    mira::integrations::herenow::Provider,
    ops::{Publication, publish_notification},
};
use std::time::Duration;

const REVIEW: &str =
    "Publication approval or access changed. Review the files and destination again.";
const CHANGED: &str =
    "The here.now account changed. Create a draft for the current account.";
const UNKNOWN: &str = "Publication could not be confirmed. Inspect the site in here.now before publishing again.";

pub(super) struct Attempt<'a> {
    pub pool: &'a PgPool,
    pub provider: &'a Provider,
    pub id: Uuid,
    pub token: Uuid,
    pub site: Site<File>,
    hash: String,
    control: i32,
}
async fn reset(
    tx: &mut turns::Tx<'_>,
    id: Uuid,
    state: &str,
    why: &str,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_publications SET state=$2,approval_run_id=NULL,approved_version=NULL,approved_by=NULL,approved_at=NULL,control_version=NULL,retry_after=NULL,attempt_token=NULL,started_at=NULL,phase=NULL,message=$3,version=version+1,updated_at=now() WHERE id=$1")
        .bind(id).bind(state).bind(why).execute(&mut **tx).await?;
    Ok(())
}
async fn authorized(
    tx: &mut turns::Tx<'_>,
    p: &Provider,
    id: Uuid,
    control: i32,
) -> Result<bool, Error> {
    let live:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_publications d WHERE d.id=$1 AND d.owner=$2 AND d.account_id=$3 AND d.binding_hash=$4
        AND d.control_version=$5 AND d.approved_at>clock_timestamp()-interval '15 minutes' AND (d.approval_run_id IS NULL OR EXISTS(
        SELECT FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner WHERE r.id=d.approval_run_id AND r.owner=d.owner AND r.conversation_id=d.conversation_id
        AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested AND (r.approval_revoked_at IS NULL OR d.approved_at>r.approval_revoked_at)
        AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp())) AND c.archived_at IS NULL AND c.deleted_at IS NULL
        AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at)))))")
        .bind(id).bind(&p.owner).bind(&p.account).bind(p.binding).bind(control).fetch_one(&mut **tx).await?;
    Ok(live
        && integrations::send_permission(tx, &p.owner, "here-now", p.binding).await?
            == Some(control))
}
async fn warn(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    id: Uuid,
    token: Uuid,
) -> Result<(), Error> {
    publish_notification(
        tx,
        "mira-publication",
        &Publication {
            key: format!("{id}:{token}"),
            title: "Publication needs review".into(),
            message: UNKNOWN.into(),
            severity: "warning".into(),
            destination: Some("mira".into()),
        },
        Some(&format!("human:{owner}")),
    )
    .await?;
    Ok(())
}
async fn recover(pool: &PgPool, provider: Option<&Provider>) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let lost=sqlx::query_as::<_,(Uuid,String,Uuid,Option<String>)>("SELECT id,owner,attempt_token,phase FROM mira_publications WHERE state='publishing' AND started_at<clock_timestamp()-interval '3 minutes' ORDER BY started_at,id LIMIT 50 FOR UPDATE SKIP LOCKED").fetch_all(&mut *tx).await?;
    for (id, owner, token, phase) in lost {
        if phase.is_none() {
            reset(&mut tx, id, "draft", REVIEW).await?;
        } else {
            sqlx::query("UPDATE mira_publications SET state='needs_attention',message=$2,version=version+1,updated_at=now() WHERE id=$1").bind(id).bind(UNKNOWN).execute(&mut *tx).await?;
            warn(&mut tx, &owner, id, token).await?;
        }
    }
    // Reset invalid rows in bounded groups. Eligible queued rows remain available to dispatch.
    let (owner, binding, can_send) = provider
        .map(|p| {
            (
                Some(p.owner.as_str()),
                Some(p.binding),
                p.publish_key.is_some(),
            )
        })
        .unwrap_or_default();
    let stale=sqlx::query_as::<_,(Uuid,bool)>("SELECT d.id,(h.key IS NOT NULL AND h.binding_hash IS DISTINCT FROM d.binding_hash) OR (h.key IS NULL AND (d.owner IS DISTINCT FROM $1 OR d.binding_hash IS DISTINCT FROM $2)) AS changed
        FROM mira_publications d LEFT JOIN mira_integration_receivers h ON h.key='here-now' LEFT JOIN mira_switches s ON s.owner=d.owner AND s.key='integration:here-now'
        WHERE (d.state IN ('queued','draft') AND h.key IS NOT NULL AND h.binding_hash IS DISTINCT FROM d.binding_hash)
        OR (d.state='queued' AND (d.approved_at<=clock_timestamp()-interval '15 minutes' OR d.owner IS DISTINCT FROM $1 OR d.binding_hash IS DISTINCT FROM $2 OR NOT $3
        OR s.enabled IS NOT TRUE OR s.version IS DISTINCT FROM d.control_version OR s.binding_hash IS DISTINCT FROM d.binding_hash))
        ORDER BY d.id LIMIT 50 FOR UPDATE OF d SKIP LOCKED")
        .bind(owner).bind(binding).bind(can_send).fetch_all(&mut *tx).await?;
    for (id, changed) in stale {
        if changed {
            reset(&mut tx, id, "cancelled", CHANGED).await?
        } else {
            reset(&mut tx, id, "draft", REVIEW).await?
        }
    }
    tx.commit().await?;
    Ok(())
}

impl Attempt<'_> {
    pub(super) async fn receipt(
        &self,
        phase: &str,
        slug: &str,
        version: &str,
    ) -> Result<(), Error> {
        let saved=sqlx::query("UPDATE mira_publications SET phase=$3,slug=$4,provider_version_id=$5,version=version+1,updated_at=now() WHERE id=$1 AND attempt_token=$2 AND state IN ('publishing','needs_attention')")
            .bind(self.id).bind(self.token).bind(phase).bind(slug).bind(version).execute(self.pool).await?;
        if saved.rows_affected() != 1 {
            return Err(Error::conflict("Publication attempt changed."));
        }
        Ok(())
    }
    pub(super) async fn guard(&self, phase: Option<&str>) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        automations::controls(&mut tx, &self.provider.owner).await?;
        let row=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_publications WHERE id=$1 AND owner=$2 AND attempt_token=$3 AND content_hash=$4 AND state='publishing' FOR UPDATE").bind(self.id).bind(&self.provider.owner).bind(self.token).bind(&self.hash).fetch_optional(&mut *tx).await?;
        if row.is_none()
            || !authorized(&mut tx, self.provider, self.id, self.control).await?
            || files(&mut tx, &self.provider.owner, &self.site.selections()).await?
                != self.site.files
        {
            return Err(Error::forbidden(
                "Publication approval or selected files changed.",
            ));
        }
        if let Some(phase) = phase {
            sqlx::query("UPDATE mira_publications SET phase=$2,version=version+1,updated_at=now() WHERE id=$1")
                .bind(self.id).bind(phase).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        Ok(())
    }
    async fn finish(&self, success: Option<String>) -> Result<(), Error> {
        let mut tx = self.pool.begin().await?;
        let row=sqlx::query_as::<_,(Option<String>,)>("SELECT phase FROM mira_publications WHERE id=$1 AND owner=$2 AND attempt_token=$3 AND state='publishing' FOR UPDATE")
            .bind(self.id).bind(&self.provider.owner).bind(self.token).fetch_optional(&mut *tx).await?;
        match (row, success) {
            (Some(_), Some(message)) => {
                sqlx::query("UPDATE mira_publications SET state='published',message=$2,phase=NULL,version=version+1,updated_at=now() WHERE id=$1").bind(self.id).bind(message).execute(&mut *tx).await?;
                crate::event_as(
                    &mut tx,
                    &self.provider.owner,
                    "worker:here-now",
                    "publication.published",
                    &self.id.to_string(),
                )
                .await?;
            }
            (Some((Some(_),)), None) => {
                sqlx::query("UPDATE mira_publications SET state='needs_attention',message=$2,version=version+1,updated_at=now() WHERE id=$1").bind(self.id).bind(UNKNOWN).execute(&mut *tx).await?;
                warn(&mut tx, &self.provider.owner, self.id, self.token).await?;
            }
            (Some((None,)), None) => reset(&mut tx, self.id, "draft", REVIEW).await?,
            (None, _) => (),
        }
        tx.commit().await?;
        Ok(())
    }
}
async fn claim<'a>(
    pool: &'a PgPool,
    p: &'a Provider,
) -> Result<Option<Attempt<'a>>, Error> {
    let mut tx = pool.begin().await?;
    if !automations::try_controls(&mut tx, &p.owner).await? {
        return Ok(None);
    }
    let row=sqlx::query("SELECT id,content_hash,content,control_version FROM mira_publications WHERE owner=$1 AND state='queued' AND binding_hash=$2 AND (retry_after IS NULL OR retry_after<=clock_timestamp())
        AND NOT EXISTS(SELECT FROM mira_publications WHERE owner=$1 AND state='publishing') ORDER BY approved_at,id LIMIT 1 FOR UPDATE SKIP LOCKED")
        .bind(&p.owner).bind(p.binding).fetch_optional(&mut *tx).await?;
    let Some(row) = row else { return Ok(None) };
    let id = row.try_get("id")?;
    let control = row.try_get("control_version")?;
    let hash: String = row.try_get("content_hash")?;
    let site: Result<Site<File>, _> = serde_json::from_value(row.try_get("content")?);
    if let Ok(mut site) = site
        && site.validate().is_ok()
        && turns::fingerprint(&site)? == hash
        && authorized(&mut tx, p, id, control).await?
    {
        let token = Uuid::now_v7();
        sqlx::query("UPDATE mira_publications SET state='publishing',attempt_token=$2,started_at=clock_timestamp(),phase=NULL,slug=NULL,provider_version_id=NULL,retry_after=NULL,message=NULL,version=version+1,updated_at=now() WHERE id=$1").bind(id).bind(token).execute(&mut *tx).await?;
        tx.commit().await?;
        return Ok(Some(Attempt {
            pool,
            provider: p,
            id,
            token,
            site,
            hash,
            control,
        }));
    }
    reset(&mut tx, id, "draft", REVIEW).await?;
    tx.commit().await?;
    Ok(None)
}
pub(in crate::mira) async fn cycle(
    pool: &PgPool,
    p: Option<&Provider>,
) -> Result<(), Error> {
    recover(pool, p).await?;
    if let Some(p) = p
        && let Some(key) = &p.publish_key
        && let Some(attempt) = claim(pool, p).await?
    {
        let result = tokio::time::timeout(Duration::from_secs(120), attempt.publish(key))
            .await
            .ok()
            .and_then(Result::ok);
        attempt.finish(result).await?;
    }
    Ok(())
}
