use super::*;
use crate::mira::{
    automations,
    code_job::Content,
    improvements,
    integration_records::execution,
    turns::{self, Tx},
};
use sqlx::Row;

pub(super) struct Job {
    pub id: Uuid,
    pub token: Uuid,
    pub binding: Target,
    pub content: Content,
    pub recovery: bool,
    hash: String,
    content_hash: String,
    control: Option<i32>,
    chat: Option<Uuid>,
    task: Option<Uuid>,
}
fn lost() -> Error {
    Error::conflict("The local code lease or approval changed.")
}
pub(super) async fn transaction(pool: &PgPool) -> Result<Tx<'_>, Error> {
    let mut tx = pool.begin().await?;
    sqlx::query("SET LOCAL statement_timeout='5s'")
        .execute(&mut *tx)
        .await?;
    sqlx::query("SET LOCAL lock_timeout='4s'")
        .execute(&mut *tx)
        .await?;
    Ok(tx)
}
impl Job {
    async fn eligible(&self, tx: &mut Tx<'_>) -> Result<bool, Error> {
        let owner = &self.binding.owner;
        if self.control.is_none()
            || main_binding::permission(tx, owner, &self.hash).await? != self.control
            || !improvements::code_action_allowed(tx, owner, self.id, false).await?
        {
            return Ok(false);
        }
        crate::mira::code_job::origin_allowed(tx, owner, self.id).await
    }
    pub(super) async fn guard(&self, tx: &mut Tx<'_>) -> Result<(), Error> {
        automations::controls(tx, &self.binding.owner).await?;
        let current=sqlx::query_scalar::<_,Uuid>("SELECT id FROM mira_daytona_jobs WHERE id=$1 AND owner=$2 AND content_hash=$3 AND binding_hash=$4 AND execution_target='main' AND lease_token=$5 AND state='running' AND NOT cancel_requested AND deadline>clock_timestamp() AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(self.id).bind(&self.binding.owner).bind(&self.content_hash).bind(&self.hash).bind(self.token).fetch_optional(&mut **tx).await?;
        if current.is_none() || !self.eligible(tx).await? {
            return Err(lost());
        }
        execution::links(tx, &self.binding.owner, self.chat, self.task, &self.content)
            .await
    }
    pub(super) async fn renew(&self, pool: &PgPool) -> Result<(), Error> {
        let mut tx = transaction(pool).await?;
        self.guard(&mut tx).await?;
        sqlx::query("UPDATE mira_daytona_jobs SET lease_expires_at=clock_timestamp()+interval '90 seconds' WHERE id=$1 AND lease_token=$2").bind(self.id).bind(self.token).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn phase(
        &self,
        pool: &PgPool,
        from: &str,
        to: &str,
        id: Option<&str>,
        settled: bool,
        guard: bool,
    ) -> Result<(), Error> {
        let mut tx = transaction(pool).await?;
        if guard {
            self.guard(&mut tx).await?;
        }
        let changed=sqlx::query("UPDATE mira_daytona_jobs SET phase=$3,local_container_id=coalesce(local_container_id,$4),local_creation_settled=local_creation_settled OR $5,updated_at=now() WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() AND cleanup='pending' AND phase=$6 AND ($4::text IS NULL OR local_container_id IS NULL OR local_container_id=$4)")
            .bind(self.id).bind(self.token).bind(to).bind(id).bind(settled).bind(from).execute(&mut *tx).await?;
        if changed.rows_affected() != 1 {
            return Err(lost());
        }
        tx.commit().await?;
        Ok(())
    }
    pub(super) async fn cleaning(
        &self,
        pool: &PgPool,
    ) -> Result<Option<(Option<String>, bool)>, Error> {
        let mut tx = transaction(pool).await?;
        let row=sqlx::query("SELECT local_container_id,local_creation_settled,phase,cleanup FROM mira_daytona_jobs WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() FOR UPDATE")
            .bind(self.id).bind(self.token).fetch_optional(&mut *tx).await?.ok_or_else(lost)?;
        let cleanup: String = row.try_get("cleanup")?;
        if cleanup == "confirmed" {
            return Ok(None);
        }
        let settled = row.try_get::<bool, _>("local_creation_settled")?
            || row.try_get::<String, _>("phase")? == "admitted";
        let id = row.try_get("local_container_id")?;
        if cleanup != "pending" {
            return Err(lost());
        }
        sqlx::query("UPDATE mira_daytona_jobs SET phase='cleaning',local_creation_settled=$3,updated_at=now() WHERE id=$1 AND lease_token=$2").bind(self.id).bind(self.token).bind(settled).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(Some((id, settled)))
    }
    pub(super) async fn cleaned(&self, pool: &PgPool) -> Result<(), Error> {
        let n=sqlx::query("UPDATE mira_daytona_jobs SET cleanup='confirmed',phase='collecting',updated_at=now() WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() AND phase='cleaning' AND cleanup='pending'").bind(self.id).bind(self.token).execute(pool).await?;
        if n.rows_affected() != 1 {
            return Err(lost());
        }
        Ok(())
    }
    pub(super) async fn interrupt(&self, pool: &PgPool) -> Result<(), Error> {
        sqlx::query("UPDATE mira_daytona_jobs SET state=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'needs_attention' END,outcome=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'needs_attention' END,phase=CASE WHEN cleanup='confirmed' THEN 'closed' ELSE 'cleaning' END,retry_at=CASE WHEN cleanup='pending' THEN now()+interval '30 seconds' END,message='Local execution could not be confirmed. Cleanup is tracked separately; work was not replayed.',version=version+1,updated_at=now() WHERE id=$1 AND lease_token=$2 AND lease_expires_at>now() AND phase<>'closed'").bind(self.id).bind(self.token).execute(pool).await?;
        Ok(())
    }
}
pub(super) async fn claim(pool: &PgPool, target: &Target) -> Result<Option<Job>, Error> {
    let mut tx = transaction(pool).await?;
    // Admission is polled. Other owners of these locks keep their current turn.
    if !automations::try_controls(&mut tx, &target.owner).await? {
        return Ok(None);
    }
    let admission: bool = sqlx::query_scalar(
        "SELECT pg_try_advisory_xact_lock(hashtextextended('mira:daytona:admission',0))",
    )
    .fetch_one(&mut *tx)
    .await?;
    if !admission {
        return Ok(None);
    }
    let Some(row)=sqlx::query("SELECT id,binding,binding_hash,content,content_hash,conversation_id,task_id,control_version,state,coalesce(approved_at>clock_timestamp()-interval '15 minutes',false) AS fresh FROM mira_daytona_jobs WHERE execution_target='main' AND owner=$1 AND binding->>'hostId'=$2 AND (cleanup='pending' OR (state='running' AND phase='collecting') OR state='queued') AND (lease_expires_at IS NULL OR lease_expires_at<=now()) AND (retry_at IS NULL OR retry_at<=now()) ORDER BY (state='queued'),approved_at,id LIMIT 1 FOR UPDATE SKIP LOCKED")
        .bind(&target.owner).bind(target.host_id.to_string()).fetch_optional(&mut *tx).await? else{return Ok(None);};
    let original: Target = serde_json::from_value(row.try_get("binding")?)?;
    if !original.valid()
        || original.owner != target.owner
        || original.host_id != target.host_id
    {
        return Err(lost());
    }
    let job = Job {
        id: row.try_get("id")?,
        token: Uuid::now_v7(),
        binding: original,
        hash: row.try_get("binding_hash")?,
        content: serde_json::from_value(row.try_get("content")?)?,
        content_hash: row.try_get("content_hash")?,
        control: row.try_get("control_version")?,
        chat: row.try_get("conversation_id")?,
        task: row.try_get("task_id")?,
        recovery: row.try_get::<String, _>("state")? != "queued",
    };
    if !job.recovery {
        if !crate::mira::code_job::capacity(&mut tx).await? {
            return Ok(None);
        }
        let mut approved = row.try_get::<bool, _>("fresh")?
            && job.hash == target.hash()?
            && job.hash == job.binding.hash()?
            && turns::fingerprint(&job.content)? == job.content_hash
            && job.content.fixed(job.id).is_ok()
            && job.eligible(&mut tx).await?;
        if approved
            && let Err(e) =
                execution::links(&mut tx, &target.owner, job.chat, job.task, &job.content)
                    .await
        {
            if e.0.is_server_error() {
                return Err(e);
            }
            approved = false;
        }
        if !approved {
            sqlx::query("UPDATE mira_daytona_jobs SET state=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'draft' END,approval_run_id=NULL,approved_at=NULL,control_version=NULL,version=version+1,message='Local approval or input changed. Review this job again.' WHERE id=$1").bind(job.id).execute(&mut *tx).await?;
            tx.commit().await?;
            return Ok(None);
        }
        sqlx::query("UPDATE mira_daytona_jobs SET state='running',phase='admitted',cleanup='pending',started_at=clock_timestamp(),deadline=clock_timestamp()+interval '15 minutes',message=NULL,version=version+1 WHERE id=$1").bind(job.id).execute(&mut *tx).await?;
    }
    sqlx::query("UPDATE mira_daytona_jobs SET lease_token=$2,lease_expires_at=clock_timestamp()+interval '90 seconds',retry_at=NULL,updated_at=now() WHERE id=$1").bind(job.id).bind(job.token).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(Some(job))
}
