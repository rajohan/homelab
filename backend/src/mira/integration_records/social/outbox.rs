//! A chosen post, comment or operator-entered verification answer is submitted once.
use super::*;
use crate::{
    mira::integrations::moltbook::Provider,
    ops::{Publication, publish_notification},
};
use chrono::{DateTime, Utc};
mod response;
use response::Outcome;

const UNKNOWN: &str =
    "Moltbook did not confirm this attempt. Inspect the submission before trying again.";
const REVIEW: &str = "Review required: Approval expired or Moltbook access changed. Review this action again.";
const EXPIRED: &str =
    "Verification expired or access changed. Inspect the existing content in Moltbook.";
const SUBMITTED: &str =
    "Moltbook accepted this content. Moderation may still affect its visibility.";
const CHALLENGE: &str =
    "Moltbook requires verification. Answer the displayed challenge before it expires.";

async fn warn(
    tx: &mut turns::Tx<'_>,
    owner: &str,
    id: Uuid,
    token: Uuid,
    challenge: bool,
    why: &str,
) -> Result<(), Error> {
    publish_notification(
        tx,
        "mira-social",
        &Publication {
            key: format!("{id}:{token}"),
            title: if challenge {
                "Moltbook verification required"
            } else {
                "Moltbook submission needs review"
            }
            .into(),
            message: why.into(),
            severity: "warning".into(),
            destination: Some("mira".into()),
        },
        Some(&format!("human:{owner}")),
    )
    .await?;
    Ok(())
}

// An operator-entered answer has its own approval. A chat submission also needs its
// originating manual run, conversation and task to remain authorized.
const LIVE:&str="SELECT EXISTS(SELECT FROM mira_social_drafts d WHERE d.id=$1 AND d.owner=$2 AND d.approved_at>clock_timestamp()-interval '15 minutes' AND (d.state IN ('queued','publishing') OR d.expires_at>clock_timestamp()) AND
    (d.state='verification_required' OR d.approval_run_id IS NULL OR EXISTS(SELECT FROM mira_runs r JOIN mira_conversations c ON c.id=r.conversation_id AND c.owner=r.owner WHERE r.id=d.approval_run_id AND r.owner=d.owner AND r.conversation_id=d.conversation_id
        AND r.manual AND r.automation_id IS NULL AND NOT r.cancel_requested AND (r.approval_revoked_at IS NULL OR d.approved_at>r.approval_revoked_at) AND (r.state='completed' OR (r.state='running' AND r.lease_expires_at>clock_timestamp()))
        AND c.archived_at IS NULL AND c.deleted_at IS NULL AND NOT EXISTS(SELECT FROM mira_tasks t WHERE t.id=r.task_id AND t.owner=r.owner AND (t.deleted_at IS NOT NULL OR t.work_stopped_at>=r.created_at)))))";
struct Ticket {
    id: Uuid,
    owner: String,
    version: i32,
    state: String,
    binding_hash: String,
    control_stamp: String,
}
impl Ticket {
    fn from_row(row: sqlx::postgres::PgRow) -> Result<Self, sqlx::Error> {
        Ok(Self {
            id: row.try_get("id")?,
            owner: row.try_get("owner")?,
            version: row.try_get("version")?,
            state: row.try_get("state")?,
            binding_hash: row.try_get("binding_hash")?,
            control_stamp: row.try_get("control_stamp")?,
        })
    }
    async fn live(
        &self,
        tx: &mut turns::Tx<'_>,
        p: Option<&Provider>,
    ) -> Result<bool, Error> {
        let Some(p) = p.filter(|p| {
            p.owner == self.owner && p.hash == self.binding_hash && p.can_publish()
        }) else {
            return Ok(false);
        };
        Ok(
            stamp(tx, &p.owner, p.hash).await?.as_ref() == Some(&self.control_stamp)
                && sqlx::query_scalar::<_, bool>(LIVE)
                    .bind(self.id)
                    .bind(&self.owner)
                    .fetch_one(&mut **tx)
                    .await?,
        )
    }
}
async fn reset(tx: &mut turns::Tx<'_>, id: Uuid, create: bool) -> Result<(), Error> {
    if create {
        sqlx::query("UPDATE mira_social_drafts SET state='draft',approval_run_id=NULL,approved_version=NULL,approved_by=NULL,approved_at=NULL,control_stamp=NULL,attempt_token=NULL,started_at=NULL,retry_after=NULL,message=$2,version=version+1,updated_at=now() WHERE id=$1").bind(id).bind(REVIEW).execute(&mut **tx).await?;
    } else {
        sqlx::query("UPDATE mira_social_drafts SET state='needs_attention',answer=NULL,verification_code=NULL,message=$2,version=version+1,updated_at=now() WHERE id=$1").bind(id).bind(EXPIRED).execute(&mut **tx).await?;
    }
    Ok(())
}
async fn recover(pool: &PgPool, p: Option<&Provider>) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let lost=sqlx::query_as::<_,(Uuid,String,Uuid)>("UPDATE mira_social_drafts SET state='needs_attention',answer=NULL,verification_code=NULL,message=$1,version=version+1,updated_at=now() WHERE id IN (SELECT id FROM mira_social_drafts WHERE state IN ('publishing','verifying') AND started_at<clock_timestamp()-interval '2 minutes' ORDER BY started_at,id LIMIT 50 FOR UPDATE SKIP LOCKED) RETURNING id,owner,attempt_token").bind(UNKNOWN).fetch_all(&mut *tx).await?;
    for (id, owner, token) in lost {
        warn(&mut tx, &owner, id, token, false, UNKNOWN).await?;
    }
    tx.commit().await?;
    let ids=sqlx::query_as::<_,(Uuid,String)>("SELECT id,owner FROM mira_social_drafts WHERE state IN ('queued','verification_required','queued_verification') ORDER BY approved_at,id LIMIT 50").fetch_all(pool).await?;
    for (id, owner) in ids {
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &owner).await?;
        let candidate=sqlx::query("SELECT id,owner,version,state,binding_hash,control_stamp FROM mira_social_drafts WHERE id=$1 AND owner=$2 AND state IN ('queued','verification_required','queued_verification') FOR UPDATE").bind(id).bind(&owner).try_map(Ticket::from_row).fetch_optional(&mut *tx).await?;
        if let Some(t) = candidate
            && !t.live(&mut tx, p).await?
        {
            reset(&mut tx, id, t.state == "queued").await?;
        }
        tx.commit().await?;
    }
    Ok(())
}
struct Attempt {
    ticket: Ticket,
    token: Uuid,
    content: Content,
    hash: String,
    verification: Option<(String, String, String)>,
}
impl Attempt {
    async fn claim(pool: &PgPool, p: &Provider) -> Result<Option<Self>, Error> {
        let candidate=sqlx::query("SELECT id,owner,version,state,binding_hash,control_stamp FROM mira_social_drafts WHERE owner=$1 AND binding_hash=$2 AND state IN ('queued','queued_verification') AND approved_at>clock_timestamp()-interval '15 minutes' AND (retry_after IS NULL OR retry_after<=clock_timestamp()) AND NOT EXISTS(SELECT FROM mira_social_drafts a WHERE a.owner=$1 AND a.state IN ('publishing','verifying')) AND NOT EXISTS(SELECT FROM mira_social_cooldowns WHERE owner=$1 AND until>clock_timestamp()) ORDER BY (state='queued_verification') DESC,approved_at,id LIMIT 1").bind(&p.owner).bind(p.hash).try_map(Ticket::from_row).fetch_optional(pool).await?;
        let Some(t) = candidate else { return Ok(None) };
        let mut tx = pool.begin().await?;
        let eligible = t.live(&mut tx, Some(p)).await?;
        tx.commit().await?;
        if !eligible {
            return Ok(None);
        }
        if p.preflight().await.is_err() {
            sqlx::query("UPDATE mira_social_drafts SET retry_after=now()+interval '30 seconds' WHERE id=$1 AND version=$2 AND state=$3").bind(t.id).bind(t.version).bind(&t.state).execute(pool).await?;
            return Ok(None);
        }
        let mut tx = pool.begin().await?;
        if !automations::try_controls(&mut tx, &t.owner).await? {
            return Ok(None);
        }
        if !t.live(&mut tx, Some(p)).await? {
            return Ok(None);
        }
        let create = t.state == "queued";
        let token = Uuid::now_v7();
        let row=sqlx::query("UPDATE mira_social_drafts SET state=$5,attempt_token=$6,started_at=clock_timestamp(),message=NULL,retry_after=NULL,version=version+1,updated_at=now() WHERE id=$1 AND owner=$2 AND state=$3 AND version=$4 AND (state='queued' OR expires_at>clock_timestamp()) AND NOT EXISTS(SELECT FROM mira_social_cooldowns WHERE owner=$2 AND until>clock_timestamp()) AND NOT EXISTS(SELECT FROM mira_social_drafts WHERE owner=$2 AND state IN ('publishing','verifying')) RETURNING content,content_hash,verification_code,answer,provider_id")
            .bind(t.id).bind(&t.owner).bind(&t.state).bind(t.version).bind(if create{"publishing"}else{"verifying"}).bind(token).fetch_optional(&mut *tx).await?;
        let Some(row) = row else { return Ok(None) };
        let hash: String = row.try_get("content_hash")?;
        let parsed: Result<Content, _> = serde_json::from_value(row.try_get("content")?);
        let verification = if create {
            None
        } else {
            let code = row.try_get::<Option<String>, _>("verification_code")?;
            let answer = row.try_get::<Option<String>, _>("answer")?;
            let id = row.try_get::<Option<String>, _>("provider_id")?;
            code.zip(answer)
                .zip(id)
                .filter(|((code, answer), id)| {
                    !code.is_empty()
                        && code.encode_utf16().count() <= 512
                        && valid_answer(answer)
                        && integrations::identifier(id)
                })
                .map(|((code, answer), id)| (code, answer, id))
        };
        if let Ok(content) = parsed
            && content.fingerprint().ok().as_ref() == Some(&hash)
            && (create || verification.is_some())
        {
            tx.commit().await?;
            return Ok(Some(Self {
                ticket: t,
                token,
                hash,
                content,
                verification,
            }));
        }
        reset(&mut tx, t.id, create).await?;
        tx.commit().await?;
        Ok(None)
    }
    async fn guard(&self, pool: &PgPool, p: &Provider) -> Result<bool, Error> {
        let t = &self.ticket;
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &t.owner).await?;
        let claimed=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_social_drafts WHERE id=$1 AND owner=$2 AND attempt_token=$3 AND state=$4 AND content_hash=$5 FOR UPDATE").bind(t.id).bind(&t.owner).bind(self.token).bind(if self.verification.is_some(){"verifying"}else{"publishing"}).bind(&self.hash).fetch_optional(&mut *tx).await?.is_some();
        let allowed = claimed && t.live(&mut tx, Some(p)).await?;
        if claimed && !allowed {
            reset(&mut tx, t.id, self.verification.is_none()).await?;
        }
        tx.commit().await?;
        Ok(allowed)
    }
    async fn finish(&self, pool: &PgPool, outcome: Outcome) -> Result<(), Error> {
        let t = &self.ticket;
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &t.owner).await?;
        let mut receipt = None;
        let mut challenge = None;
        let status = match outcome {
            Outcome::Limited(delay) => {
                sqlx::query("INSERT INTO mira_social_cooldowns(owner,until) VALUES($1,$2) ON CONFLICT(owner) DO UPDATE SET until=GREATEST(mira_social_cooldowns.until,EXCLUDED.until)").bind(&t.owner).bind(delay).execute(&mut *tx).await?;
                if self.verification.is_none() {
                    sqlx::query("UPDATE mira_social_drafts SET state='queued',retry_after=$3,message='Moltbook rate limit reached. Delivery will wait while approval remains valid.',version=version+1,updated_at=now() WHERE id=$1 AND attempt_token=$2 AND state='publishing'").bind(t.id).bind(self.token).bind(delay).execute(&mut *tx).await?;
                    tx.commit().await?;
                    return Ok(());
                }
                "needs_attention"
            }
            Outcome::Confirmed {
                id,
                status,
                verification,
            } => {
                receipt = id;
                challenge = verification;
                status
            }
            Outcome::Unknown => "needs_attention",
        };
        let state = if challenge
            .as_ref()
            .is_some_and(|c| c.expires_at <= Utc::now())
        {
            "needs_attention"
        } else {
            status
        };
        let msg = match state {
            "submitted" => SUBMITTED,
            "verification_required" => CHALLENGE,
            _ => UNKNOWN,
        };
        let saved=sqlx::query("UPDATE mira_social_drafts SET state=$3,provider_id=COALESCE($4,provider_id),verification_code=$5,challenge=$6,expires_at=$7,answer=NULL,message=$8,version=version+1,updated_at=now() WHERE id=$1 AND attempt_token=$2 AND state IN ('publishing','verifying','needs_attention')").bind(t.id).bind(self.token).bind(state).bind(receipt).bind(challenge.as_ref().filter(|_|state=="verification_required").map(|c|&c.code)).bind(challenge.as_ref().map(|c|&c.text)).bind(challenge.as_ref().map(|c|c.expires_at)).bind(msg).execute(&mut *tx).await?.rows_affected();
        if saved == 1 && state != "submitted" {
            warn(
                &mut tx,
                &t.owner,
                t.id,
                self.token,
                state == "verification_required",
                msg,
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
}
pub(in crate::mira) async fn cycle(
    pool: &PgPool,
    p: Option<&Provider>,
) -> Result<(), Error> {
    recover(pool, p).await?;
    let Some(p) = p.filter(|p| p.can_publish()) else {
        return Ok(());
    };
    if let Some(attempt) = Attempt::claim(pool, p).await?
        && attempt.guard(pool, p).await?
    {
        let result = response::submit(p, &attempt)
            .await
            .unwrap_or(Outcome::Unknown);
        attempt.finish(pool, result).await?;
    }
    Ok(())
}
