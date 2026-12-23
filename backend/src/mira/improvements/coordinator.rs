//! Resume an accepted improvement without inheriting a model lease or GitHub write authority.
use super::{automatic::Submission, *};
use crate::mira::runtime::Runtime;
use crate::{
    attachments::{FileIdentity, Reservations},
    ops::{Publication, publish_notification},
};
use sqlx::Row;
mod review;

pub(in crate::mira) struct Attempt {
    id: Uuid,
    token: Uuid,
    run: Uuid,
    chat: Uuid,
    automation: Uuid,
    state: String,
    pub(in crate::mira) owner: String,
    pub(in crate::mira) github_control: i32,
    binding: String,
    content: Value,
    hash: String,
}
impl Attempt {
    fn actor(&self) -> String {
        format!("policy:{}", self.automation)
    }
    async fn claim(pool: &PgPool) -> Result<Option<Self>, Error> {
        let Some((id,owner))=sqlx::query_as::<_,(Uuid,String)>("SELECT id,owner FROM mira_improvements WHERE state IN ('queued','checking','publishing') AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()) ORDER BY id LIMIT 1")
            .fetch_optional(pool).await? else {return Ok(None)};
        let mut tx = pool.begin().await?;
        if !automations::try_controls(&mut tx, &owner).await? {
            return Ok(None);
        }
        let token = Uuid::now_v7();
        let row=sqlx::query("UPDATE mira_improvements SET lease_token=$2,lease_expires_at=clock_timestamp()+interval '3 minutes'
            WHERE id=$1 AND owner=$3 AND state IN ('queued','checking','publishing') AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp())
            RETURNING run_id,conversation_id,automation_id,state,binding_hash,github_control,content,content_hash")
            .bind(id).bind(token).bind(&owner).fetch_optional(&mut *tx).await?;
        tx.commit().await?;
        Ok(row.map(|r| Self {
            id,
            token,
            owner,
            run: r.get("run_id"),
            chat: r.get("conversation_id"),
            automation: r.get("automation_id"),
            state: r.get("state"),
            binding: r.get("binding_hash"),
            github_control: r.get("github_control"),
            content: r.get("content"),
            hash: r.get("content_hash"),
        }))
    }
    async fn lock<'a>(&self, pool: &'a PgPool) -> Result<Tx<'a>, Error> {
        let mut tx = pool.begin().await?;
        automations::controls(&mut tx, &self.owner).await?;
        sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_improvements WHERE id=$1 AND owner=$2 AND lease_token=$3 AND state=$4 AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(self.id).bind(&self.owner).bind(self.token).bind(&self.state).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("The improvement lease changed."))?;
        Ok(tx)
    }
    async fn allowed(&self, db: &mut PgConnection) -> Result<bool, Error> {
        let b = Binding::load(&self.owner)?;
        if b.hash.as_deref() != Some(&self.binding)
            || !permission(db, &self.owner, self.id, false, false).await?
        {
            return Ok(false);
        }
        let grant = read(db, &self.owner, self.automation, &b).await?;
        Ok(grant.enabled && grant.current && grant.available)
    }
    async fn guarded<'a>(&self, pool: &'a PgPool) -> Result<Tx<'a>, Error> {
        let mut tx = self.lock(pool).await?;
        if !self.allowed(&mut tx).await? {
            return Err(Error::forbidden("Automatic code permission changed."));
        }
        Ok(tx)
    }
    pub(in crate::mira) async fn guard(&self, pool: &PgPool) -> Result<(), Error> {
        self.guarded(pool).await?.commit().await?;
        Ok(())
    }
    async fn finish(
        &self,
        tx: &mut Tx<'_>,
        state: &str,
        message: &str,
        number: Option<i32>,
    ) -> Result<(), Error> {
        let link = number
            .map(|n| {
                format!(
                    "\n\n[Draft PR #{n}](https://github.com/rajohan/homelab/pull/{n})"
                )
            })
            .unwrap_or_default();
        // A source check may fail before a proposal, or even a job, exists.
        let (job, proposal): (bool, bool) = sqlx::query_as(
            "SELECT EXISTS(SELECT FROM mira_code_jobs WHERE owner=$1 AND id=$2),
                    EXISTS(SELECT FROM mira_code_publications WHERE owner=$1 AND id=$2)",
        )
        .bind(&self.owner)
        .bind(self.id)
        .fetch_one(&mut **tx)
        .await?;
        let related = if proposal {
            format!(
                "[View change](/jobs?history=code&change={}#history)",
                self.id
            )
        } else if job {
            format!("[View check](/jobs?history=code&check={}#history)", self.id)
        } else {
            "[Code history](/jobs?history=code#history)".into()
        };
        let report = reports::create_as(
            tx,
            &self.owner,
            json!({
                "title":format!("Automatic code change: {}",state.replace('_'," ")),
                "kind":"improvement", "taskId":null,
                "markdown":format!("{message}\n\n{related}{link}")
            }),
            Some(self.run),
            &self.actor(),
        )
        .await?;
        let report: Uuid = serde_json::from_value(report["id"].clone())?;
        sqlx::query("UPDATE mira_improvements SET state=$2,message=$3,report_id=$4,updated_at=clock_timestamp() WHERE id=$1")
            .bind(self.id).bind(state).bind(message).bind(report).execute(&mut **tx).await?;
        crate::event_as(
            tx,
            &self.owner,
            &self.actor(),
            &format!("improvement.{state}"),
            &self.id.to_string(),
        )
        .await?;
        let notify:bool=sqlx::query_scalar("SELECT EXISTS(SELECT FROM mira_automations a JOIN mira_improvement_grants g ON g.automation_id=a.id AND g.owner=a.owner
            WHERE a.id=$1 AND a.owner=$2 AND a.deleted_at IS NULL AND a.delivery<>'silent' AND g.enabled
            AND NOT EXISTS(SELECT FROM mira_switches WHERE owner=a.owner AND key='autonomy' AND NOT enabled)
            AND (SELECT count(*) FROM mira_switches WHERE owner=a.owner AND key IN ('automation:'||a.id::text,'code:main','integration:github') AND enabled)=3)")
            .bind(self.automation).bind(&self.owner).fetch_one(&mut **tx).await?;
        if state != "cancelled" && notify {
            let published = state == "published";
            publish_notification(
                tx,
                "mira",
                &Publication {
                    key: format!("improvement:{}", self.id),
                    title: if published {
                        "Mira code change ready"
                    } else {
                        "Mira code change needs attention"
                    }
                    .into(),
                    message: message.into(),
                    severity: if published { "info" } else { "warning" }.into(),
                    destination: Some("reports".into()),
                },
                Some(&format!("human:{}", self.owner)),
            )
            .await?;
        }
        Ok(())
    }
    async fn cancel_children(&self, tx: &mut Tx<'_>) -> Result<(), Error> {
        sqlx::query(crate::mira::code_job::cancel_job!(""))
            .bind(&self.owner)
            .bind(self.id)
            .execute(&mut **tx)
            .await?;
        sqlx::query("UPDATE mira_code_publications SET state='cancelled',version=version+1,updated_at=now(),message='Automatic code permission changed.' WHERE id=$1 AND owner=$2 AND state IN ('draft','queued')")
            .bind(self.id).bind(&self.owner).execute(&mut **tx).await?;
        Ok(())
    }
    async fn publication(&self, tx: &mut Tx<'_>, authorized: bool) -> Result<(), Error> {
        let row=sqlx::query_as::<_,(String,Option<i32>,bool)>("SELECT p.state,p.number,coalesce(p.content_hash=i.publication_hash,false) FROM mira_code_publications p JOIN mira_improvements i ON i.id=p.id AND i.owner=p.owner WHERE p.id=$1 AND p.owner=$2 FOR SHARE OF p")
            .bind(self.id).bind(&self.owner).fetch_optional(&mut **tx).await?;
        let Some((state, number, exact)) = row else {
            return self
                .finish(tx, "failed", "The recorded code proposal is missing.", None)
                .await;
        };
        let (outcome, message) = match (state.as_str(), exact) {
            ("published", true) if number.is_some_and(|n| n > 0) => {
                return self.finish(tx, "published", "The Main check passed, cleanup was confirmed and GitHub verified the draft pull request.", number).await;
            }
            ("queued" | "publishing", true) => return Ok(()),
            ("draft", true)
                if authorized
                    && serde_json::from_value::<Submission>(self.content.clone())
                        .is_ok_and(|q| q.needs_workflow_review()) =>
            {
                return Ok(());
            }
            ("cancelled", _) => (
                "cancelled",
                "Publication was cancelled. Review the recorded proposal in Jobs.",
            ),
            ("draft", _) => (
                "failed",
                "Publication stopped before dispatch. Review the recorded proposal in Jobs.",
            ),
            _ => (
                "needs_attention",
                "The publication outcome needs review. Inspect the existing GitHub attempt in Jobs.",
            ),
        };
        self.finish(tx, outcome, message, None).await
    }
    async fn successful_check(
        &self,
        tx: &mut Tx<'_>,
        authorized: bool,
    ) -> Result<bool, Error> {
        let r=sqlx::query("SELECT j.state,j.cleanup,j.exit_code,j.cancel_requested,coalesce(j.content_hash=i.check_hash,false) AS exact
            FROM mira_code_jobs j JOIN mira_improvements i ON i.id=j.id AND i.owner=j.owner WHERE j.id=$1 AND j.owner=$2 FOR SHARE OF j")
            .bind(self.id).bind(&self.owner).fetch_optional(&mut **tx).await?;
        if let Some(r) = &r {
            let state = r.get::<&str, _>("state");
            let cleanup = r.get::<&str, _>("cleanup");
            if matches!(state, "queued" | "running")
                || cleanup == "pending" && state != "needs_attention"
            {
                return Ok(false);
            }
            if state == "needs_attention" {
                self.finish(
                    tx,
                    "needs_attention",
                    "The Main check needs operator review in Jobs.",
                    None,
                )
                .await?;
                return Ok(false);
            }
            if !authorized || state == "cancelled" || r.get::<bool, _>("cancel_requested")
            {
                self.finish(tx,"cancelled","Automatic work stopped before publication. Review the recorded Main check.",None).await?;
                return Ok(false);
            }
            if state == "completed"
                && cleanup == "confirmed"
                && r.get::<Option<i32>, _>("exit_code") == Some(0)
                && r.get::<bool, _>("exact")
            {
                return Ok(true);
            }
        }
        self.finish(
            tx,
            "failed",
            "The fixed Main check did not succeed with confirmed cleanup.",
            None,
        )
        .await?;
        Ok(false)
    }
    async fn advance(
        &self,
        pool: &PgPool,
        github: Option<&'static github::Provider>,
        runtime: &impl Runtime,
    ) -> Result<(), Error> {
        let mut tx = self.lock(pool).await?;
        let authorized = github.is_some() && self.allowed(&mut tx).await?;
        if !authorized {
            self.cancel_children(&mut tx).await?;
        }
        let proceed = match self.state.as_str() {
            "queued" if !authorized => {
                self.finish(
                    &mut tx,
                    "cancelled",
                    "Automatic coding was paused, changed or expired before the check.",
                    None,
                )
                .await?;
                false
            }
            "queued" => true,
            "checking" => self.successful_check(&mut tx, authorized).await?,
            "publishing" => {
                self.publication(&mut tx, authorized).await?;
                false
            }
            _ => false,
        };
        tx.commit().await?;
        if !proceed {
            return Ok(());
        }
        let proposal: Submission = serde_json::from_value(self.content.clone())?;
        let (bytes, plan) = proposal.checked(self.id)?;
        if proposal.hash()? != self.hash {
            return Err(Error::conflict("The submitted improvement changed."));
        }
        let checking = self.state == "checking";
        github
            .ok_or_else(|| Error::precondition("GitHub is unavailable."))?
            .improvement_source(pool, self, &proposal.commit, (!checking).then_some(plan))
            .await?;
        if checking {
            let approval = self
                .review_checked(pool, runtime, &proposal, &bytes)
                .await?;
            self.queue_publication(pool, &proposal, approval).await
        } else {
            let mut reservations = Reservations::new(pool);
            let result = self
                .queue_check(pool, &proposal, &bytes, &mut reservations)
                .await;
            reservations.finish(result).await
        }
    }
    async fn queue_check(
        &self,
        pool: &PgPool,
        q: &Submission,
        bytes: &[u8],
        reservations: &mut Reservations<'_>,
    ) -> Result<(), Error> {
        let attachment = reservations
            .prepare(
                &self.owner,
                FileIdentity::Upload(self.id),
                "improvement-edits.json".into(),
                bytes,
            )
            .await?;
        let mut tx = self.guarded(pool).await?;
        attachment.accept(&mut tx, &self.actor()).await?;
        crate::attachments::link_reply(
            &mut tx,
            &self.owner,
            self.chat,
            self.run,
            self.id,
        )
        .await?;
        let hash = integration_records::execution::scheduled(
            &mut tx,
            &self.owner,
            self.id,
            self.chat,
            &q.commit,
            &crate::ops::sha256(bytes),
            &self.actor(),
        )
        .await?;
        sqlx::query("UPDATE mira_improvements SET state='checking',check_hash=$2,updated_at=now() WHERE id=$1").bind(self.id).bind(hash).execute(&mut *tx).await?;
        crate::event_as(
            &mut tx,
            &self.owner,
            &self.actor(),
            "improvement.check_queued",
            &self.id.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
    async fn queue_publication(
        &self,
        pool: &PgPool,
        q: &Submission,
        approval: Option<review::Approval>,
    ) -> Result<(), Error> {
        let mut tx = self.guarded(pool).await?;
        if !self.successful_check(&mut tx, true).await? {
            tx.commit().await?;
            return Ok(());
        }
        if let Some(approval) = approval {
            approval.record(&mut tx, self).await?;
        }
        let review = q.needs_workflow_review();
        let hash = integration_records::code::scheduled(
            &mut tx,
            &self.owner,
            self.chat,
            self.automation,
            q.proposal(self.id),
            review,
        )
        .await?;
        let message = review
            .then_some("Review the checked workflow or local action before publishing.");
        sqlx::query("UPDATE mira_improvements SET state='publishing',publication_hash=$2,message=$3,updated_at=now() WHERE id=$1").bind(self.id).bind(hash).bind(message).execute(&mut *tx).await?;
        let topic = if review {
            "improvement.review_required"
        } else {
            "improvement.publication_queued"
        };
        crate::event_as(
            &mut tx,
            &self.owner,
            &self.actor(),
            topic,
            &self.id.to_string(),
        )
        .await?;
        tx.commit().await?;
        Ok(())
    }
}
pub(in crate::mira) async fn cycle(
    pool: &PgPool,
    github: Option<&'static github::Provider>,
    runtime: &impl Runtime,
) -> Result<(), Error> {
    let Some(a) = Attempt::claim(pool).await? else {
        return Ok(());
    };
    if let Err(e) = a.advance(pool, github, runtime).await {
        if e.0 == axum::http::StatusCode::INTERNAL_SERVER_ERROR || a.state == "publishing"
        {
            return Err(e);
        }
        if let Ok(mut tx) = a.lock(pool).await {
            if a.allowed(&mut tx).await? {
                a.finish(&mut tx, "failed", &e.1, None).await?;
            } else {
                a.cancel_children(&mut tx).await?;
                a.finish(
                    &mut tx,
                    "cancelled",
                    "Automatic code permission changed before the next step.",
                    None,
                )
                .await?;
            }
            tx.commit().await?;
        }
        tracing::warn!(improvement_id = %a.id, status = %e.0, "Scheduled improvement stopped");
    }
    sqlx::query("UPDATE mira_improvements SET lease_token=NULL,lease_expires_at=NULL WHERE id=$1 AND lease_token=$2").bind(a.id).bind(a.token).execute(pool).await?;
    Ok(())
}
