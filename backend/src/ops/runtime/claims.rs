use super::{Completion, INSPECTION_PREFIX};
use crate::{
    Error,
    calendar::automatic::{Interruption, Work},
    ops::{Publication, audit, lock_queue, publish_notification},
};
use serde_json::Value;
use sqlx::{PgPool, Postgres, Row, Transaction};
use uuid::Uuid;

pub(in crate::ops) struct Claim {
    pub id: Uuid,
    pub token: Uuid,
    pub action: String,
    pub payload: Value,
    pub timeout_ms: i32,
    summary: std::sync::OnceLock<(String, Option<Value>)>,
}

pub(in crate::ops) async fn notify(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<(), Error> {
    let row=sqlx::query("SELECT left(label,120) AS label,state,action,requested_by,results @? '$[*].warnings[*]' AS warnings, (action='updates.releases' AND payload->>'purpose'='prepare') IS TRUE AS preparation FROM job_runs WHERE id=$1")
        .bind(id).fetch_optional(&mut **tx).await?;
    let Some(r) = row else { return Ok(()) };
    let state: &str = r.try_get("state")?;
    if matches!(state, "queued" | "running") {
        return Ok(());
    }
    let failed = matches!(state, "failed" | "timed_out");
    if !failed
        && (!r.try_get::<&str, _>("requested_by")?.starts_with("human:")
            || r.try_get::<bool, _>("preparation")?)
    {
        return Ok(());
    }
    let warnings = state == "succeeded" && r.try_get::<bool, _>("warnings")?;
    let outcome = if warnings
        && matches!(
            r.try_get::<&str, _>("action")?,
            "updates.releases" | "homelab.dependencies"
        ) {
        "incomplete"
    } else if warnings {
        "warnings"
    } else if state == "timed_out" {
        "timed out"
    } else {
        state
    };
    let p = Publication {
        key: id.to_string(),
        title: format!("{}: {outcome}", r.try_get::<&str, _>("label")?),
        message: if failed {
            "The job did not complete successfully. Open Jobs to inspect its status and recorded events.".into()
        } else if warnings {
            "Open the recorded results in Jobs to see what needs attention.".into()
        } else {
            format!("The job {outcome}. Open Jobs to inspect its recorded events.")
        },
        severity: if failed {
            "error"
        } else if warnings {
            "warning"
        } else if state == "succeeded" {
            "success"
        } else {
            "info"
        }
        .into(),
        destination: Some("jobs".into()),
    };
    publish_notification(tx, "jobs", &p, None).await?;
    Ok(())
}

pub(super) async fn journal(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    state: &str,
    id: Uuid,
    message: Option<&str>,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO operation_audit(id,actor,action,target,message) VALUES($1,$2,$3,$4,$5)").bind(Uuid::now_v7()).bind(actor).bind(state).bind(id.to_string()).bind(message).execute(&mut **tx).await?;
    crate::events::append(tx, "system:operations", state, &id.to_string()).await
}

async fn recover(tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
    let rows=sqlx::query("SELECT id,cancel_requested,started_at IS NULL AS unstarted, retry_safe AND attempt<attempt_limit AND NOT(action='updates.releases' AND EXISTS(SELECT 1 FROM job_runs queued WHERE queued.action='updates.releases' AND queued.state='queued' AND NOT queued.cancel_requested AND queued.id!=lost.id AND (queued.payload->>'source' IS NULL OR queued.payload->>'source'=lost.payload->>'source'))) AS retry FROM job_runs lost WHERE state='running' AND lease_expires_at<=now() LIMIT 100 FOR UPDATE SKIP LOCKED").fetch_all(&mut **tx).await?;
    for row in rows {
        let id: Uuid = row.try_get("id")?;
        // `started_at` is written as the last step before the handler starts. Without it
        // nothing ran, so the job is queued again and keeps its attempt.
        let unstarted: bool = row.try_get("unstarted")?;
        let state = if row.try_get("cancel_requested")? {
            "cancelled"
        } else if unstarted || row.try_get("retry")? {
            "queued"
        } else {
            "failed"
        };
        let message = if unstarted {
            "The worker could not confirm ownership before starting."
        } else {
            "Worker ownership expired; external outcome may be unknown."
        };
        sqlx::query("DELETE FROM resource_leases WHERE run_id=$1")
            .bind(id)
            .execute(&mut **tx)
            .await?;
        sqlx::query(
            "UPDATE job_runs SET state=$2,
                attempt=attempt-CASE WHEN $4 AND $2='queued' THEN 1 ELSE 0 END,
                worker_id=NULL,lease_token=NULL,lease_expires_at=NULL,
                available_at=now()+interval '5 seconds',
                started_at=CASE WHEN $2<>'queued' THEN started_at END,
                finished_at=CASE WHEN $2<>'queued' THEN now() END,
                message=$3 WHERE id=$1",
        )
        .bind(id)
        .bind(state)
        .bind(message)
        .bind(unstarted)
        .execute(&mut **tx)
        .await?;
        journal(
            tx,
            "system:recovery",
            &format!("jobs.{state}"),
            id,
            Some(message),
        )
        .await?;
        if !unstarted {
            Work::Job(id).finish(tx).await?;
        }
        notify(tx, id).await?;
    }
    Ok(())
}

pub(super) async fn claim(
    pool: &PgPool,
    worker: Uuid,
    keys: &[String],
) -> Result<Option<Claim>, Error> {
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (capacity,general):(i32,i32)=sqlx::query_as("SELECT capacity,capacity-reserved_capacity FROM workers WHERE id=$1 AND NOT draining AND heartbeat_at>now()-interval '30 seconds' FOR UPDATE").bind(worker).fetch_optional(&mut *tx).await?.ok_or_else(||Error::conflict("Worker registration is not live."))?;
    recover(&mut tx).await?;
    let paused:bool=sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM worker_control WHERE id=1 AND paused) OR EXISTS(SELECT 1 FROM release_deployments WHERE finished_at IS NULL) OR EXISTS(SELECT 1 FROM operation_snapshots WHERE key='maintenance.proxmox.active')").fetch_one(&mut *tx).await?;
    if paused {
        tx.commit().await?;
        return Ok(None);
    }
    let row=sqlx::query(r#"WITH occupancy AS (
            SELECT count(*) AS busy,count(*) FILTER(WHERE NOT(resource_class IN('light','network') AND timeout_ms<=60000)) AS general
            FROM job_runs WHERE state='running' AND worker_id=$1)
        SELECT id,action,payload,timeout_ms,resource_keys
        FROM job_runs,occupancy WHERE state='queued' AND available_at<=now() AND action=ANY($2)
          AND busy<$3 AND ((resource_class IN('light','network') AND timeout_ms<=60000) OR general<$4)
          AND NOT EXISTS(SELECT 1 FROM resource_leases WHERE key=ANY(job_runs.resource_keys))
          AND NOT EXISTS(SELECT 1 FROM job_runs active WHERE active.state='running' AND(active.resource_class='exclusive'
             OR job_runs.resource_class='exclusive' OR(active.resource_class='host-heavy' AND job_runs.resource_class='host-heavy')))
        ORDER BY priority DESC, CASE WHEN available_at<=now()-interval '2 minutes' THEN 2 WHEN starts_with(requested_by,'human:')
             OR(requested_by='system:updates' AND resource_class='interactive' AND starts_with(action,'maintenance.')) THEN 1 ELSE 0 END DESC,id
        LIMIT 1 FOR UPDATE OF job_runs SKIP LOCKED"#).bind(worker).bind(keys).bind(capacity).bind(general).fetch_optional(&mut *tx).await?;
    let Some(row) = row else {
        tx.commit().await?;
        return Ok(None);
    };
    let claim = Claim {
        id: row.try_get("id")?,
        token: Uuid::now_v7(),
        action: row.try_get("action")?,
        payload: row.try_get("payload")?,
        timeout_ms: row.try_get("timeout_ms")?,
        summary: Default::default(),
    };
    sqlx::query("UPDATE job_runs SET state='running',attempt=attempt+1,started_at=NULL,worker_id=$2,lease_token=$3,lease_expires_at=now()+interval '30 seconds',message=NULL WHERE id=$1")
        .bind(claim.id).bind(worker).bind(claim.token).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO resource_leases(key,run_id,lease_token) SELECT key,$1,$2 FROM unnest($3::text[]) key")
        .bind(claim.id).bind(claim.token).bind(row.try_get::<Vec<String>,_>("resource_keys")?).execute(&mut *tx).await?;
    audit(
        &mut tx,
        &format!("worker:{worker}"),
        "jobs.started",
        &claim.id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(Some(claim))
}

impl Claim {
    /// Return a job whose handler never started to the queue at once, without counting the
    /// attempt. If this fails, recovery does the same once the lease has expired.
    pub async fn release(&self, pool: &PgPool) -> Result<bool, Error> {
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let released=sqlx::query("UPDATE job_runs SET state='queued',attempt=attempt-1,started_at=NULL,worker_id=NULL,lease_token=NULL,lease_expires_at=NULL,available_at=now() WHERE id=$1 AND state='running' AND lease_token=$2 AND NOT cancel_requested")
            .bind(self.id).bind(self.token).execute(&mut *tx).await?.rows_affected()==1;
        if released {
            sqlx::query("DELETE FROM resource_leases WHERE run_id=$1 AND lease_token=$2")
                .bind(self.id)
                .bind(self.token)
                .execute(&mut *tx)
                .await?;
            journal(
                &mut tx,
                "system:worker",
                "jobs.queued",
                self.id,
                Some("The worker could not confirm ownership before starting."),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(released)
    }
    /// Record that the handler is about to start and renew the lease, so time spent waiting to claim the job is
    /// not counted as time the job ran.
    pub async fn begin(&self, pool: &PgPool) -> Result<bool, Error> {
        self.extend(pool, true).await
    }
    pub async fn renew(&self, pool: &PgPool) -> Result<bool, Error> {
        self.extend(pool, false).await
    }
    async fn extend(&self, pool: &PgPool, starting: bool) -> Result<bool, Error> {
        let updated = sqlx::query(concat!(
            include_str!("live_claim.sql"),
            " UPDATE job_runs j
              SET started_at=CASE WHEN $3 THEN clock_timestamp() ELSE j.started_at END,
                  lease_expires_at=clock_timestamp()+interval '30 seconds'
              FROM owned WHERE j.id=owned.id AND NOT owned.cancel_requested"
        ))
        .bind(self.id)
        .bind(self.token)
        .bind(starting)
        .execute(pool)
        .await?;
        Ok(updated.rows_affected() == 1)
    }
    /// Obtain a database-only transaction whose writes are fenced by this live claim.
    pub async fn transaction<'p>(
        &self,
        pool: &'p PgPool,
    ) -> Result<Transaction<'p, Postgres>, Error> {
        self.fenced(pool, false).await
    }
    pub async fn queue_transaction<'p>(
        &self,
        pool: &'p PgPool,
    ) -> Result<Transaction<'p, Postgres>, Error> {
        self.fenced(pool, true).await
    }
    async fn fenced<'p>(
        &self,
        pool: &'p PgPool,
        queue: bool,
    ) -> Result<Transaction<'p, Postgres>, Error> {
        let mut tx = pool.begin().await?;
        if queue {
            lock_queue(&mut tx).await?;
        }
        let live: bool = sqlx::query_scalar(concat!(
            include_str!("live_claim.sql"),
            " SELECT EXISTS(SELECT FROM owned WHERE NOT cancel_requested)"
        ))
        .bind(self.id)
        .bind(self.token)
        .fetch_one(&mut *tx)
        .await?;
        if !live {
            return Err(Error::conflict("Worker ownership changed."));
        }
        Ok(tx)
    }
    /// Record the affected targets after preflight, while this attempt still owns the job.
    pub async fn maintenance(
        &self,
        pool: &PgPool,
        impact: Interruption,
    ) -> Result<(), Error> {
        let mut tx = self.transaction(pool).await?;
        Work::Job(self.id).start(&mut tx, impact).await?;
        tx.commit().await?;
        super::super::delivery::before_dispatch(pool).await;
        // Cancellation or expiry during delivery must still prevent dispatch.
        if !self.renew(pool).await? {
            return Err(Error::conflict("Worker ownership changed."));
        }
        Ok(())
    }

    /// Keep one request in flight. A slow or failed status write must never
    /// cancel, repeat or delay handling an operation already sent to the host.
    pub async fn wait_for_host<T>(
        &self,
        pool: &PgPool,
        message: &str,
        request: impl Future<Output = T>,
    ) -> T {
        let start = tokio::time::Instant::now();
        let updates = async {
            let period = std::time::Duration::from_secs(30);
            let mut ticks = tokio::time::interval_at(start + period, period);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                ticks.tick().await;
                let elapsed = start.elapsed().as_secs();
                if self
                    .report_wait(pool, &format!("{message} · {elapsed} s elapsed"))
                    .await
                    .is_err()
                {
                    tracing::warn!(job=%self.id, "Could not publish host wait time");
                }
            }
        };
        tokio::select! {
            biased;
            result = request => result,
            () = updates => unreachable!(),
        }
    }

    async fn report_wait(&self, pool: &PgPool, message: &str) -> Result<(), Error> {
        let mut tx = self.transaction(pool).await?;
        // This optional write locks the same row as lease renewal. Bound it on
        // the server, since dropping a Rust future can leave SQL running.
        sqlx::query("SET LOCAL statement_timeout = '2s'")
            .execute(&mut *tx)
            .await?;
        self.write_progress(tx, message).await
    }

    /// Keep the final report on success. Intermediate messages only belong in history.
    pub fn summary(&self, message: &str) -> Result<(), Error> {
        self.finish_report(message, None)
    }

    /// Save final receipts with the successful settlement, never on a retry or lost lease.
    pub fn finish_report(
        &self,
        message: &str,
        receipts: Option<Value>,
    ) -> Result<(), Error> {
        self.summary
            .set((message.to_owned(), receipts))
            .map_err(|_| Error::conflict("The job already has a final report."))
    }

    pub async fn progress(&self, pool: &PgPool, message: &str) -> Result<(), Error> {
        self.write_progress(self.transaction(pool).await?, message)
            .await
    }

    async fn write_progress(
        &self,
        mut tx: Transaction<'_, Postgres>,
        message: &str,
    ) -> Result<(), Error> {
        let changed = sqlx::query(
            "UPDATE job_runs SET message=$2 WHERE id=$1 AND message IS DISTINCT FROM $2",
        )
        .bind(self.id)
        .bind(message)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() != 0 {
            sqlx::query("INSERT INTO operation_audit(id,actor,action,target,message) SELECT $1,'system:worker','jobs.progress',$2,$3 WHERE (SELECT count(*) FROM operation_audit WHERE target=$2 AND action='jobs.progress')<1000")
                .bind(Uuid::now_v7()).bind(self.id.to_string()).bind(message).execute(&mut *tx).await?;
            crate::events::append(
                &mut tx,
                "system:operations",
                "jobs.progress",
                &self.id.to_string(),
            )
            .await?;
        }
        tx.commit().await?;
        Ok(())
    }
    /// Record the outcome of a job this worker still owns.
    /// Return the committed queue state, or None if recovery owns the outcome.
    pub async fn settle(
        &self,
        pool: &PgPool,
        outcome: Completion,
    ) -> Result<Option<&'static str>, Error> {
        let mut tx = pool.begin().await?;
        lock_queue(&mut tx).await?;
        let run = sqlx::query(concat!(
            include_str!("live_claim.sql"),
            " SELECT cancel_requested,attempt,retry_safe,retry_safe AND attempt<attempt_limit
                AND NOT(action='updates.releases' AND EXISTS(
                    SELECT FROM job_runs q WHERE q.action='updates.releases'
                    AND q.state='queued' AND NOT q.cancel_requested AND q.id!=r.id
                    AND (q.payload->>'source' IS NULL OR q.payload->>'source'=r.payload->>'source')
                )) AS retry FROM owned r"
        ))
        .bind(self.id)
        .bind(self.token)
        .fetch_optional(&mut *tx)
        .await?;
        let state = if let Some(r) = run {
            let cancelled = r.try_get::<bool, _>("cancel_requested")?;
            // Work that finished before a cancellation was noticed did happen, so it is not
            // reported as cancelled.
            let state = if matches!(outcome, Completion::Succeeded) {
                "succeeded"
            } else if cancelled || matches!(outcome, Completion::ManualReview) {
                "cancelled"
            } else if r.try_get("retry")? {
                "queued"
            } else if matches!(outcome, Completion::TimedOut) {
                "timed_out"
            } else {
                "failed"
            };
            let message = match outcome {
                Completion::Succeeded => {
                    self.summary.get().map(|(text, _)| text.as_str())
                }
                Completion::ManualReview => Some(crate::ops::updates::REVIEW),
                Completion::TimedOut => Some("Execution exceeded its time limit."),
                Completion::Interrupted => Some("Execution was interrupted."),
                Completion::Refused(message) => Some(message),
                Completion::Failed => Some(
                    "Execution failed; inspect the integration's health and configuration.",
                ),
            };
            let attempt: i32 = r.try_get("attempt")?;
            let receipts = self.summary.get().and_then(|(_, rows)| rows.as_ref());
            let backoff = (1i32 << attempt.clamp(0, 6)).min(60);
            // A check left in the queue across a reboot can exhaust both attempts
            // before the guest is ready. Release the slot and leases while it waits.
            let retry_inspection = state == "queued"
                && matches!(outcome, Completion::Failed | Completion::TimedOut)
                && self.action.starts_with(INSPECTION_PREFIX);
            // Between attempts the previous start and progress belong to the journal.
            sqlx::query(
                "UPDATE job_runs SET state=$2,lease_token=NULL,lease_expires_at=NULL,worker_id=NULL,
                    started_at=CASE WHEN $2<>'queued' THEN started_at END,
                    finished_at=CASE WHEN $2<>'queued' THEN now() END,
                    available_at=now()+CASE WHEN $6 AND requested_by='system:scheduler' AND EXISTS(
                        SELECT FROM workers w WHERE w.id=job_runs.worker_id
                        AND job_runs.created_at<w.started_at AND job_runs.started_at>=w.started_at
                        AND job_runs.started_at<w.started_at+interval '1 minute'
                    ) THEN interval '1 minute' ELSE $3*interval '1 second' END,message=$4,
                    results=CASE WHEN $2='succeeded' THEN COALESCE($5,results) ELSE results END
                 WHERE id=$1",
            )
                .bind(self.id).bind(state).bind(f64::from(backoff)).bind(message).bind(receipts)
                .bind(retry_inspection).execute(&mut *tx).await?;
            sqlx::query("DELETE FROM resource_leases WHERE run_id=$1 AND lease_token=$2")
                .bind(self.id)
                .bind(self.token)
                .execute(&mut *tx)
                .await?;
            journal(
                &mut tx,
                "system:worker",
                &format!("jobs.{state}"),
                self.id,
                message,
            )
            .await?;
            // Only non-retryable jobs can submit disruptive changes.
            if !r.try_get::<bool, _>("retry_safe")? {
                Work::Job(self.id).finish(&mut tx).await?;
            }
            notify(&mut tx, self.id).await?;
            Some(state)
        } else {
            None
        };
        tx.commit().await?;
        Ok(state)
    }
}
