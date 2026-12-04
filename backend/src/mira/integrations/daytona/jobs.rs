//! Advance one reviewed operation per lease. A durable intent precedes every provider write.
use super::{
    Configured, cleanup, configuration,
    control::{Provider, Purpose, Scope},
    program,
};
use crate::{
    Error,
    attachments::{self, FileIdentity, PendingFile},
    mira::{
        activity,
        code_job::{self, CHECK_PREFIX, Content},
    },
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use sqlx::PgPool;
use uuid::Uuid;
mod journal;

struct Job {
    id: Uuid,
    owner: String,
    token: Uuid,
    hash: String,
    content_hash: String,
    control: Option<i32>,
    chat: Option<Uuid>,
    task: Option<Uuid>,
    content: Content,
    phase: String,
    sandbox: Option<String>,
    command: Option<String>,
    uploaded: i32,
    renew: bool,
}
impl Job {
    async fn step(
        &self,
        pool: &PgPool,
        cfg: &Configured,
        provider: &Provider<'_>,
    ) -> Result<(), Error> {
        let name = format!("mira-{}-{}", &cfg.binding.hash[..16], self.id);
        let stage = format!("/tmp/homelab-mira/{}", self.id);
        let wire =
            program::command(self.id, &self.content, cfg.target.platform_image.as_ref())?;
        if self.phase == "admitted" {
            provider.preflight().await?;
            self.before(pool, cfg, "creating", false).await?;
            let id = provider.create(self.id, &name, &self.hash).await?;
            return self.after(pool, "creating", "waiting", Some(&id)).await;
        }
        let id = self.sandbox.as_deref().ok_or_else(journal::lost)?;
        let inspect =
            || provider.inspect(self.id, &name, &self.hash, Some(id), Purpose::Execute);
        let mut s = inspect().await?.ok_or_else(journal::lost)?;
        if self.phase == "waiting"
            && matches!(
                s.status.as_str(),
                "queued" | "pending" | "assigned" | "booting"
            )
        {
            return self.before(pool, cfg, "waiting", false).await;
        }
        if !s.ready(&cfg.target) {
            return Err(journal::lost());
        }
        if self.phase == "waiting" || self.renew {
            self.before(pool, cfg, &self.phase, true).await?;
            provider.reset_idle(&s).await?;
            if self.phase != "waiting" {
                return Ok(());
            }
            // A reset receipt does not contain the new idle deadline or connection address.
            s = inspect().await?.ok_or_else(journal::lost)?;
            if !s.ready(&cfg.target) {
                return Err(journal::lost());
            }
        }
        match self.phase.as_str() {
            "waiting" => {
                if let Some(image) = &cfg.target.platform_image
                    && self.content.command.starts_with(CHECK_PREFIX)
                {
                    let bytes = program::load().map_err(Error::precondition)?;
                    if crate::ops::sha256(&bytes) != image.bootstrap_sha256 {
                        return Err(journal::lost());
                    }
                    let tool = provider.toolbox(&s, Scope::Files).await?;
                    self.before(pool, cfg, "opening", false).await?;
                    tool.upload(&format!("{stage}/check"), bytes).await?;
                    return self.after(pool, "opening", "inputs", None).await;
                }
                self.before(pool, cfg, "inputs", false).await
            }
            "inputs" => {
                let idx = usize::try_from(self.uploaded).map_err(|_| journal::lost())?;
                if let Some(input) = self.content.inputs.get(idx) {
                    let (_, bytes) =
                        attachments::read(pool, &self.owner, input.id).await?;
                    if bytes.len() > homelab_workspace::check::ARTIFACT_BYTES
                        || crate::ops::sha256(&bytes) != input.sha256
                    {
                        return Err(journal::lost());
                    }
                    let tool = provider.toolbox(&s, Scope::Files).await?;
                    self.before(pool, cfg, "uploading", false).await?;
                    tool.upload(&format!("{stage}/inputs/{}", input.name), bytes)
                        .await?;
                    return self.after(pool, "uploading", "inputs", None).await;
                }
                if idx != self.content.inputs.len() {
                    return Err(journal::lost());
                }
                let tool = provider.toolbox(&s, Scope::Exec).await?;
                self.before(pool, cfg, "submitting", false).await?;
                let process = tool.submit(self.id, &wire).await?;
                self.after(pool, "submitting", "executing", Some(&process))
                    .await
            }
            "executing" => {
                let process = self.command.as_deref().ok_or_else(journal::lost)?;
                let tool = provider.toolbox(&s, Scope::Exec).await?;
                let Some(code) = tool.exit(self.id, process, &wire).await? else {
                    return Ok(());
                };
                let logs = tool.logs(process).await.ok();
                let (stdout, stderr, combined) = logs
                    .as_ref()
                    .map(|l| (l.stdout.as_str(), l.stderr.as_str(), l.combined.as_str()))
                    .unwrap_or_default();
                let mut record = activity::record::command(
                    "daytona",
                    &self.content.command,
                    combined,
                    Some(code.into()),
                );
                if logs.is_none() {
                    record["truncated"] = json!(true);
                }
                let mut tx = pool.begin().await?;
                self.guard(&mut tx, cfg).await?;
                let n=sqlx::query("UPDATE mira_daytona_jobs SET exit_code=$3,stdout=$4,stderr=$5,output=$6,outcome=CASE WHEN $3=0 THEN 'completed' ELSE 'failed' END,phase='collecting',message=$7,version=version+1,updated_at=now() WHERE id=$1 AND lease_token=$2 AND phase='executing'")
                    .bind(self.id).bind(self.token).bind(code).bind(stdout).bind(stderr).bind(combined).bind(logs.is_none().then_some("Complete process logs were unavailable.")).execute(&mut *tx).await?;
                if n.rows_affected() != 1 {
                    return Err(journal::lost());
                }
                code_job::record_command(&mut tx, &self.owner, self.id, record).await?;
                tx.commit().await?;
                Ok(())
            }
            "collecting" => {
                let files=sqlx::query_scalar::<_,Value>("SELECT files FROM mira_daytona_jobs WHERE id=$1 AND lease_token=$2 AND phase='collecting'").bind(self.id).bind(self.token).fetch_optional(pool).await?.ok_or_else(journal::lost)?;
                let files = files.as_array().ok_or_else(journal::lost)?;
                let next = self.content.outputs.iter().find(|name| {
                    !files
                        .iter()
                        .any(|f| f["name"].as_str() == Some(name.as_str()))
                });
                let Some(name) = next else {
                    return self.before(pool, cfg, "cleaning", false).await;
                };
                let tool = provider.toolbox(&s, Scope::Files).await?;
                let bytes = tool.download(&format!("{stage}/outputs/{name}")).await?;
                // Keep the existing attachment identity when resuming an interrupted collection.
                let hash = Sha256::digest(serde_json::to_vec(&(
                    "daytona-output-v1",
                    self.id,
                    name,
                ))?);
                let mut raw = [0u8; 16];
                raw.copy_from_slice(&hash[..16]);
                raw[6] = 0x40 | (raw[6] & 0x0f);
                raw[8] = 0x80 | (raw[8] & 0x0f);
                let file = PendingFile::prepare(
                    pool,
                    &self.owner,
                    FileIdentity::Upload(Uuid::from_bytes(raw)),
                    name.clone(),
                    &bytes,
                )
                .await?;
                let mut tx = pool.begin().await?;
                self.guard(&mut tx, cfg).await?;
                let meta = file.accept(&mut tx, "worker:daytona").await?;
                sqlx::query(
                    "UPDATE mira_attachments SET work_job_id=$3 WHERE id=$1 AND owner=$2",
                )
                .bind(meta.id)
                .bind(&self.owner)
                .bind(self.id)
                .execute(&mut *tx)
                .await?;
                let entry = json!([{"id":meta.id,"name":name}]);
                let n=sqlx::query("UPDATE mira_daytona_jobs SET files=files||$3::jsonb,version=version+1,updated_at=now() WHERE id=$1 AND lease_token=$2 AND phase='collecting' AND NOT files @> $3::jsonb").bind(self.id).bind(self.token).bind(entry).execute(&mut *tx).await?;
                if n.rows_affected() != 1 {
                    return Err(journal::lost());
                }
                tx.commit().await?;
                Ok(())
            }
            _ => Err(journal::lost()),
        }
    }
}
pub(crate) async fn cycle(pool: &PgPool) -> Result<(), Error> {
    journal::expire(pool).await?;
    cleanup::cycle(pool).await?;
    let Some(cfg) = configuration().map_err(Error::precondition)? else {
        return Ok(());
    };
    let Some(job) = journal::claim(pool, cfg).await? else {
        return Ok(());
    };
    let attempt = async {
        let provider = Provider::new(cfg)?;
        let mut tx = pool.begin().await?;
        job.guard(&mut tx, cfg).await?;
        tx.commit().await?;
        job.step(pool, cfg, &provider).await
    };
    let result = tokio::time::timeout(std::time::Duration::from_secs(65), attempt).await;
    if !matches!(result, Ok(Ok(()))) {
        // Admitted means the create request was never sent. Any later uncertainty goes to cleanup.
        sqlx::query("UPDATE mira_daytona_jobs SET state=CASE WHEN phase='admitted' THEN CASE WHEN cancel_requested THEN 'cancelled' ELSE 'draft' END ELSE 'needs_attention' END,
          cleanup=CASE WHEN phase='admitted' THEN 'not_needed' ELSE 'pending' END,
          outcome=CASE WHEN cancel_requested THEN 'cancelled' WHEN phase<>'admitted' THEN 'needs_attention' END,
          approved_at=CASE WHEN phase<>'admitted' THEN approved_at END,control_version=CASE WHEN phase<>'admitted' THEN control_version END,
          approval_run_id=CASE WHEN phase<>'admitted' THEN approval_run_id END,started_at=CASE WHEN phase<>'admitted' THEN started_at END,deadline=CASE WHEN phase<>'admitted' THEN deadline END,
          message=CASE WHEN phase='admitted' THEN 'Cloud execution did not start. Check the project configuration and review the job again.' ELSE 'Execution could not be confirmed. Cleanup will verify the original sandbox.' END,
          phase=CASE WHEN phase<>'admitted' THEN 'cleaning' WHEN cancel_requested THEN 'closed' ELSE 'idle' END,version=version+1,updated_at=now()
          WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp()").bind(job.id).bind(job.token).execute(pool).await?;
    }
    sqlx::query("UPDATE mira_daytona_jobs SET lease_token=NULL,lease_expires_at=NULL,retry_at=CASE WHEN phase IN ('waiting','executing') THEN clock_timestamp()+interval '2 seconds' END WHERE id=$1 AND lease_token=$2").bind(job.id).bind(job.token).execute(pool).await?;
    Ok(())
}
