use super::*;
use crate::ops::{Publication, publish_notification};
use provider::Provider;
use sqlx::PgConnection;

const UNKNOWN: &str = "Delivery could not be confirmed. Check the sent mailbox before taking any further action; this email will not be sent again automatically.";
const REVOKED: &str = "Review required: Delivery approval expired or AgentMail access changed. Review this action again before sending.";
const INBOX_CHANGED: &str = "AgentMail was removed or its inbox changed. This email was cancelled before sending. Create a new draft for the current inbox if needed.";
const FILE_CHANGED: &str = "The email attachments could not be verified. Check the selected files, save and review the draft again.";

async fn release(
    db: &mut PgConnection,
    id: Uuid,
    state: &str,
    why: &str,
) -> Result<(), Error> {
    sqlx::query("UPDATE mira_mail_drafts SET state=$2,approval_run_id=NULL,approved_version=NULL,approved_by=NULL,approved_at=NULL,control_version=NULL,retry_after=NULL,attempt_token=NULL,started_at=NULL,message=$3,version=version+1,updated_at=clock_timestamp() WHERE id=$1")
        .bind(id).bind(state).bind(why).execute(db).await?;
    Ok(())
}
async fn warn(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    id: Uuid,
    token: Uuid,
) -> Result<(), Error> {
    publish_notification(
        tx,
        "mira-mail",
        &Publication {
            key: format!("{id}:{token}"),
            title: "Email delivery needs review".into(),
            message: UNKNOWN.into(),
            severity: "warning".into(),
            destination: Some("mira".into()),
        },
        Some(&format!("human:{owner}")),
    )
    .await?;
    Ok(())
}

/// A manual chat's delegated consent remains valid only while its originating work is authorized.
async fn authorized(db: &mut PgConnection, owner: &str, id: Uuid) -> Result<bool, Error> {
    Ok(sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_mail_drafts d JOIN mira_switches s ON s.owner=d.owner AND s.key='integration:agentmail'
      WHERE d.id=$1 AND d.owner=$2 AND s.enabled AND s.version=d.control_version AND s.binding_hash=d.binding_hash AND d.approved_at>clock_timestamp()-interval '15 minutes'
      AND (d.approval_run_id IS NULL OR EXISTS(SELECT FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner
          WHERE r.id=d.approval_run_id AND r.owner=d.owner AND (r.approval_revoked_at IS NULL OR d.approved_at>r.approval_revoked_at) AND r.automation_id IS NULL AND r.manual AND NOT r.cancel_requested
          AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp())) AND c.archived_at IS NULL AND c.deleted_at IS NULL
          AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at)))))")
        .bind(id).bind(owner).fetch_one(db).await?)
}
pub(super) async fn receiver_matches(
    db: &mut PgConnection,
    hash: &str,
) -> Result<bool, Error> {
    Ok(sqlx::query_scalar::<_,bool>("SELECT binding_hash IS NOT DISTINCT FROM $1 AND heartbeat_at>clock_timestamp()-interval '45 seconds' FROM mira_integration_receivers WHERE key='agentmail' FOR SHARE")
        .bind(hash).fetch_optional(db).await?.unwrap_or(false))
}
pub(in crate::mira) async fn reconcile(
    pool: &PgPool,
    provider: Option<&Provider>,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let abandoned:Vec<(Uuid,String,Uuid)>=sqlx::query_as("UPDATE mira_mail_drafts SET state='needs_attention',message=$1,version=version+1,updated_at=now()
      WHERE id IN (SELECT id FROM mira_mail_drafts WHERE state='sending' AND started_at<now()-interval '2 minutes' ORDER BY id LIMIT 50 FOR UPDATE SKIP LOCKED) RETURNING id,owner,attempt_token")
       .bind(UNKNOWN).fetch_all(&mut *tx).await?;
    for (id, owner, token) in abandoned {
        warn(&mut tx, &owner, id, token).await?;
    }
    tx.commit().await?;
    let candidates:Vec<(Uuid,String)>=sqlx::query_as("SELECT id,owner FROM mira_mail_drafts d WHERE state='queued' OR (state='draft' AND
      (EXISTS(SELECT FROM mira_integration_receivers h WHERE key='agentmail' AND h.binding_hash IS DISTINCT FROM d.binding_hash)
      OR (NOT EXISTS(SELECT FROM mira_integration_receivers WHERE key='agentmail') AND (d.owner IS DISTINCT FROM $1 OR d.binding_hash IS DISTINCT FROM $2)))) ORDER BY approved_at NULLS LAST,id LIMIT 50")
        .bind(provider.map(|p| &p.owner)).bind(provider.map(|p| &p.hash)).fetch_all(pool).await?;
    for (id, owner) in candidates {
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &owner).await?;
        let row:Option<(String,String)>=sqlx::query_as("SELECT binding_hash,state FROM mira_mail_drafts WHERE id=$1 AND owner=$2 AND state IN ('draft','queued') FOR UPDATE")
            .bind(id).bind(&owner).fetch_optional(&mut *tx).await?;
        if let Some((hash, state)) = row {
            let receiver:Option<Option<String>>=sqlx::query_scalar("SELECT binding_hash FROM mira_integration_receivers WHERE key='agentmail' FOR SHARE").fetch_optional(&mut *tx).await?;
            let local = provider.filter(|p| p.owner == owner && p.hash == hash);
            let obsolete = match receiver {
                Some(observed) => observed.as_deref() != Some(&hash),
                None => local.is_none(),
            };
            if obsolete {
                release(&mut tx, id, "cancelled", INBOX_CHANGED).await?;
            } else if state == "queued"
                && (local.is_some_and(|p| !p.can_send())
                    || !authorized(&mut tx, &owner, id).await?)
            {
                release(&mut tx, id, "draft", REVOKED).await?;
            }
        }
        tx.commit().await?;
    }
    Ok(())
}

struct Attempt {
    id: Uuid,
    token: Uuid,
    reply: Option<Reply>,
    body: Vec<u8>,
}

async fn take(tx: &mut turns::Tx<'_>, p: &Provider) -> Result<Option<Attempt>, Error> {
    if !automations::try_controls(tx, &p.owner).await? {
        return Ok(None);
    }
    if !receiver_matches(tx, &p.hash).await? {
        return Ok(None);
    }
    let row=sqlx::query("SELECT id,binding_hash,content,content_hash FROM mira_mail_drafts WHERE owner=$1 AND state='queued' AND (retry_after IS NULL OR retry_after<=clock_timestamp()) ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED")
        .bind(&p.owner).fetch_optional(&mut **tx).await?;
    let Some(row) = row else { return Ok(None) };
    let id: Uuid = row.try_get("id")?;
    if row.try_get::<String, _>("binding_hash")? != p.hash {
        release(tx, id, "cancelled", INBOX_CHANGED).await?;
        return Ok(None);
    }
    if !authorized(tx, &p.owner, id).await? {
        release(tx, id, "draft", REVOKED).await?;
        return Ok(None);
    }
    let mut content: Content = serde_json::from_value(row.try_get("content")?)?;
    content.fields.normalize()?;
    if turns::fingerprint(&content)? != row.try_get::<String, _>("content_hash")? {
        release(
            tx,
            id,
            "draft",
            "The email content changed. Save and review the draft again.",
        )
        .await?;
        return Ok(None);
    }
    if let Some(ref reply) = content.reply {
        reply.validate()?;
        match p.latest(&reply.thread_id).await {
            Err(_) => {
                sqlx::query("UPDATE mira_mail_drafts SET retry_after=clock_timestamp()+interval '30 seconds' WHERE id=$1").bind(id).execute(&mut **tx).await?;
                return Ok(None);
            }
            Ok(latest) if latest != reply.message_id => {
                release(tx,id,"cancelled","The email thread received a newer message. Create and review a new reply before sending.").await?;
                return Ok(None);
            }
            _ => {}
        }
    }
    let checked = async {
        if capture(tx, &p.owner, &content.file_ids()).await? != content.attachments {
            return Err(Error::conflict(FILE_CHANGED));
        }
        content.request_body().await
    }
    .await;
    let Ok(body) = checked else {
        release(tx, id, "draft", FILE_CHANGED).await?;
        return Ok(None);
    };
    if !authorized(tx, &p.owner, id).await? {
        release(tx, id, "draft", REVOKED).await?;
        return Ok(None);
    }
    let token = Uuid::now_v7();
    sqlx::query("UPDATE mira_mail_drafts SET state='sending',attempt_token=$2,retry_after=NULL,started_at=clock_timestamp(),message=NULL,version=version+1,updated_at=clock_timestamp() WHERE id=$1")
        .bind(id).bind(token).execute(&mut **tx).await?;
    Ok(Some(Attempt {
        id,
        token,
        reply: content.reply,
        body,
    }))
}

/// Commit the one delivery attempt before invoking the provider. An ambiguous response is never replayed.
pub(in crate::mira) async fn dispatch(
    pool: &PgPool,
    p: &Provider,
) -> Result<bool, Error> {
    if !p.can_send() {
        return Ok(false);
    }
    let mut tx = pool.begin().await?;
    let attempt = take(&mut tx, p).await?;
    tx.commit().await?;
    let Some(attempt) = attempt else {
        return Ok(false);
    };
    let Attempt {
        id,
        token,
        reply,
        body,
    } = attempt;
    let mut tx = pool.begin().await?;
    automations::controls(&mut tx, &p.owner).await?;
    let own=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_mail_drafts WHERE id=$1 AND owner=$2 AND state='sending' AND attempt_token=$3 FOR UPDATE")
        .bind(id).bind(&p.owner).bind(token).fetch_optional(&mut *tx).await?.is_some();
    if !own {
        tx.commit().await?;
        return Ok(true);
    }
    if !authorized(&mut tx, &p.owner, id).await?
        || !receiver_matches(&mut tx, &p.hash).await?
    {
        release(&mut tx, id, "draft", REVOKED).await?;
        tx.commit().await?;
        return Ok(true);
    }
    tx.commit().await?;
    let ack = p
        .send(id, reply.as_ref().map(|r| r.message_id.as_str()), body)
        .await
        .ok();
    let accepted = ack
        .as_ref()
        .is_some_and(|(_, thread)| reply.as_ref().is_none_or(|r| &r.thread_id == thread));
    let mut tx = pool.begin().await?;
    let updated=sqlx::query("UPDATE mira_mail_drafts SET state=$4,provider_message_id=$5,provider_thread_id=$6,message=$7,version=version+1,updated_at=now() WHERE id=$1 AND owner=$2 AND attempt_token=$3 AND state IN ('sending','needs_attention')")
        .bind(id).bind(&p.owner).bind(token).bind(if accepted{"sent"}else{"needs_attention"}).bind(ack.as_ref().map(|v|&v.0)).bind(ack.as_ref().map(|v|&v.1))
        .bind(if accepted{"Accepted by AgentMail. Recipient delivery is not yet confirmed."}else{UNKNOWN}).execute(&mut *tx).await?.rows_affected();
    if updated == 1 && !accepted {
        warn(&mut tx, &p.owner, id, token).await?;
    }
    tx.commit().await?;
    Ok(true)
}
