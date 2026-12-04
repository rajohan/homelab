use super::{Configured, Job};
use crate::{
    Error,
    mira::{
        automations, code_job, improvements,
        integration_records::execution,
        integrations,
        turns::{self, Tx},
    },
};
use sqlx::{PgPool, Row};
use uuid::Uuid;

pub(super) fn lost() -> Error {
    Error::conflict("Daytona approval or job ownership changed.")
}

impl Job {
    async fn eligible(&self, tx: &mut Tx<'_>, cfg: &Configured) -> Result<bool, Error> {
        if !cfg.qualified()
            || cfg.binding.owner != self.owner
            || cfg.binding.hash != self.hash
            || self.control.is_none()
            || integrations::send_permission(tx, &self.owner, "daytona", &self.hash)
                .await?
                != self.control
            || !code_job::origin_allowed(tx, &self.owner, self.id).await?
            || !improvements::code_action_allowed(tx, &self.owner, self.id, false).await?
        {
            return Ok(false);
        }
        match execution::links(tx, &self.owner, self.chat, self.task, &self.content).await
        {
            Ok(()) => Ok(true),
            Err(err) if err.0.is_server_error() => Err(err),
            Err(_) => Ok(false),
        }
    }
    pub(super) async fn guard(
        &self,
        tx: &mut Tx<'_>,
        cfg: &Configured,
    ) -> Result<(), Error> {
        automations::controls(tx, &self.owner).await?;
        let live=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_daytona_jobs WHERE id=$1 AND owner=$2 AND lease_token=$3 AND execution_target='daytona' AND content_hash=$4 AND binding_hash=$5 AND state='running' AND NOT cancel_requested AND cleanup='pending' AND deadline>clock_timestamp() AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(self.id).bind(&self.owner).bind(self.token).bind(&self.content_hash).bind(&self.hash).fetch_optional(&mut **tx).await?;
        if live.is_none() || !self.eligible(tx, cfg).await? {
            return Err(lost());
        }
        Ok(())
    }
    pub(super) async fn before(
        &self,
        pool: &PgPool,
        cfg: &Configured,
        phase: &str,
        refresh: bool,
    ) -> Result<(), Error> {
        let mut tx = pool.begin().await?;
        self.guard(&mut tx, cfg).await?;
        let n=sqlx::query("UPDATE mira_daytona_jobs SET phase=$3,deadline=CASE WHEN $5 THEN clock_timestamp()+interval '5 minutes' ELSE deadline END,lease_expires_at=clock_timestamp()+interval '90 seconds',updated_at=clock_timestamp(),version=version+1 WHERE id=$1 AND lease_token=$2 AND phase=$4")
            .bind(self.id).bind(self.token).bind(phase).bind(&self.phase).bind(refresh).execute(&mut *tx).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn after(
        &self,
        pool: &PgPool,
        previous: &str,
        next: &str,
        id: Option<&str>,
    ) -> Result<(), Error> {
        let n=sqlx::query("UPDATE mira_daytona_jobs SET phase=$3,sandbox_id=CASE WHEN $4='creating' THEN $5 ELSE sandbox_id END,command_id=CASE WHEN $4='submitting' THEN $5 ELSE command_id END,upload_index=upload_index+CASE WHEN $4='uploading' THEN 1 ELSE 0 END,version=version+1,updated_at=clock_timestamp() WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() AND phase=$4")
            .bind(self.id).bind(self.token).bind(next).bind(previous).bind(id).execute(pool).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        Ok(())
    }
}

/// A lost executor configuration must not leave an expired approval or sandbox running forever.
pub(super) async fn expire(pool: &PgPool) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    let next = sqlx::query("SELECT id,state,phase,cancel_requested FROM mira_daytona_jobs
        WHERE execution_target='daytona' AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp())
        AND ((state='queued' AND (cancel_requested OR approved_at IS NULL OR approved_at<=clock_timestamp()-interval '15 minutes'))
        OR (state='running' AND phase IN ('admitted','waiting','inputs','executing','collecting') AND (cancel_requested OR deadline<=clock_timestamp())))
        ORDER BY updated_at,id LIMIT 1 FOR UPDATE SKIP LOCKED")
        .fetch_optional(&mut *tx).await?;
    if let Some(row) = next {
        let id: Uuid = row.try_get("id")?;
        if row.try_get::<String, _>("state")? == "queued"
            || row.try_get::<String, _>("phase")? == "admitted"
        {
            reset_approval(&mut tx, id).await?;
        } else {
            sqlx::query("UPDATE mira_daytona_jobs SET phase='cleaning',outcome=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'needs_attention' END,
                message='Cloud execution stopped. Cleanup will verify the original sandbox.',retry_at=NULL,
                lease_token=NULL,lease_expires_at=NULL,version=version+1,updated_at=now() WHERE id=$1")
                .bind(id).execute(&mut *tx).await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn reset_approval(tx: &mut Tx<'_>, id: Uuid) -> Result<(), Error> {
    sqlx::query("UPDATE mira_daytona_jobs SET state=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'draft' END,
        phase=CASE WHEN cancel_requested THEN 'closed' ELSE 'idle' END,cleanup='not_needed',outcome=CASE WHEN cancel_requested THEN 'cancelled' END,
        approval_run_id=NULL,approved_at=NULL,control_version=NULL,started_at=NULL,deadline=NULL,retry_at=NULL,lease_token=NULL,lease_expires_at=NULL,
        message='The cloud approval expired or the selected input changed. Review the job again.',version=version+1,updated_at=now() WHERE id=$1")
        .bind(id).execute(&mut **tx).await?;
    Ok(())
}

pub(super) async fn claim(pool: &PgPool, cfg: &Configured) -> Result<Option<Job>, Error> {
    let mut tx = pool.begin().await?;
    let owner = &cfg.binding.owner;
    automations::controls(&mut tx, owner).await?;
    sqlx::query(
        "SELECT pg_advisory_xact_lock(hashtextextended('mira:daytona:admission',0))",
    )
    .execute(&mut *tx)
    .await?;
    let Some(row)=sqlx::query("SELECT id,content,content_hash,binding,binding_hash,control_version,conversation_id,task_id,sandbox_id,command_id,upload_index,state,phase,coalesce(approved_at>clock_timestamp()-interval '15 minutes',false) AS fresh,coalesce(deadline<=clock_timestamp()+interval '4 minutes',false) AS renew FROM mira_daytona_jobs WHERE owner=$1 AND execution_target='daytona' AND (state='queued' OR (state='running' AND cleanup='pending' AND phase IN ('admitted','waiting','inputs','executing','collecting'))) AND (lease_expires_at IS NULL OR lease_expires_at<=clock_timestamp()) AND (retry_at IS NULL OR retry_at<=clock_timestamp()) ORDER BY (state='queued'),approved_at,id LIMIT 1 FOR UPDATE SKIP LOCKED")
        .bind(owner).fetch_optional(&mut *tx).await? else {return Ok(None);};
    let queued = row.try_get::<String, _>("state")? == "queued";
    if queued && !code_job::capacity(&mut tx).await? {
        return Ok(None);
    }
    let mut job = Job {
        id: row.try_get("id")?,
        owner: owner.clone(),
        token: Uuid::now_v7(),
        hash: row.try_get("binding_hash")?,
        content_hash: row.try_get("content_hash")?,
        control: row.try_get("control_version")?,
        chat: row.try_get("conversation_id")?,
        task: row.try_get("task_id")?,
        content: serde_json::from_value(row.try_get("content")?)?,
        phase: row.try_get("phase")?,
        sandbox: row.try_get("sandbox_id")?,
        command: row.try_get("command_id")?,
        uploaded: row.try_get("upload_index")?,
        renew: row.try_get("renew")?,
    };
    let valid = job.content.normalize().is_ok()
        && turns::fingerprint(&job.content)? == job.content_hash
        && row.try_get::<serde_json::Value, _>("binding")?
            == serde_json::to_value(&cfg.target)?
        && super::program::command(
            job.id,
            &job.content,
            cfg.target.platform_image.as_ref(),
        )
        .is_ok()
        && job.eligible(&mut tx, cfg).await?;
    if !valid || (queued && !row.try_get::<bool, _>("fresh")?) {
        if queued || job.phase == "admitted" {
            reset_approval(&mut tx, job.id).await?;
        } else {
            sqlx::query("UPDATE mira_daytona_jobs SET phase='cleaning',outcome='cancelled',message='Stopped because access or the selected input changed.',version=version+1,updated_at=now() WHERE id=$1").bind(job.id).execute(&mut *tx).await?;
        }
        tx.commit().await?;
        return Ok(None);
    }
    if queued {
        sqlx::query("UPDATE mira_daytona_jobs SET state='running',phase='admitted',cleanup='pending',started_at=now(),deadline=clock_timestamp()+interval '15 minutes',message=NULL,version=version+1 WHERE id=$1").bind(job.id).execute(&mut *tx).await?;
        job.phase = "admitted".into();
    }
    sqlx::query("UPDATE mira_daytona_jobs SET lease_token=$2,lease_expires_at=clock_timestamp()+interval '90 seconds',retry_at=NULL WHERE id=$1").bind(job.id).bind(job.token).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(job))
}
