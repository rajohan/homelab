pub(super) mod backups;
pub(super) mod claims;
mod collectors;
pub(crate) use collectors::check_connection;
mod health;
mod infrastructure;
mod monitoring;
mod retention;

use crate::{
    Error,
    ops::{
        audit, lock_queue,
        maintenance::worker::PREFIX as INSPECTION_PREFIX,
        registry::{Definition, enqueue},
        schedules::Schedule,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use claims::Claim;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::{collections::BTreeMap, time::Duration};
use tokio::{
    sync::watch,
    task::JoinSet,
    time::{Instant, MissedTickBehavior},
};
use uuid::Uuid;

pub(in crate::ops) type Registry = BTreeMap<String, (Definition, String)>;

#[derive(Clone, Copy)]
pub(in crate::ops) enum Completion {
    Succeeded,
    Failed,
    TimedOut,
    Interrupted,
    ManualReview,
    Refused(&'static str),
}
impl Completion {
    fn name(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed | Self::Refused(_) => "failed",
            Self::TimedOut => "timed_out",
            Self::Interrupted => "interrupted",
            Self::ManualReview => "manual_review",
        }
    }

    // Metrics count attempts. Only a committed transition can tell us what happened to the job.
    fn log_settlement(self, state: Option<&str>) {
        let Some(outcome) = state else {
            tracing::warn!("Job ownership lost before settlement");
            return;
        };
        match outcome {
            "queued" => tracing::warn!(outcome, "Job queued for retry"),
            "cancelled" if matches!(self, Self::ManualReview) => {
                tracing::warn!(outcome, "Job needs manual review")
            }
            "cancelled" => tracing::info!(outcome, "Job cancelled"),
            "succeeded" => tracing::info!(outcome, "Job finished"),
            "timed_out" => tracing::error!(outcome, "Job timed out"),
            _ => tracing::error!(outcome, "Job failed"),
        }
    }
}

fn registry() -> Result<Registry, Error> {
    let mut entries = Registry::new();
    for raw in [retention::DEFINITION, super::dependencies::DEFINITION] {
        let def: Definition = serde_json::from_str(raw)?;
        entries.insert(def.key.clone(), (def, raw.to_owned()));
    }
    collectors::register(&mut entries)?;
    backups::control::register(&mut entries)?;
    super::security::register(&mut entries)?;
    super::editor::register(&mut entries)?;
    let has_repository = super::releases::inventory::repository()?.is_some();
    if has_repository {
        super::cloudflare::register(&mut entries)?;
        let raw = super::releases::published::DEFINITION;
        let def: Definition = serde_json::from_str(raw)?;
        entries.insert(def.key.clone(), (def, raw.into()));
    }
    super::releases::preparation::register(&mut entries, has_repository)?;
    super::applications::worker::register(&mut entries)?;
    super::updates::checker::register(&mut entries)?;
    super::updates::worker::register(&mut entries)?;
    super::updates::automatic::register(&mut entries)?;
    super::updates::configuration::register(&mut entries)?;
    super::maintenance::worker::register(&mut entries)?;
    Ok(entries)
}

fn configured_number(key: &str, default: i32, maximum: i32) -> Result<i32, Error> {
    let Some(raw) = std::env::var_os(key) else {
        return Ok(default);
    };
    raw.to_str()
        .and_then(|s| s.parse::<i32>().ok())
        .filter(|n| (1..=maximum).contains(n))
        .ok_or_else(|| Error::bad(&format!("Invalid {key}.")))
}

async fn schedule(
    pool: &PgPool,
    entries: &Registry,
    grouped: &Value,
) -> Result<(), Error> {
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    // Keep existing IDs, operator schedules and disabled switches untouched.
    let (keys, intervals): (Vec<_>, Vec<_>) = entries
        .iter()
        .filter_map(|(key, (def, _))| def.interval_seconds.map(|n| (key.as_str(), n)))
        .unzip();
    let ids: Vec<_> = keys.iter().map(|_| Uuid::now_v7()).collect();
    sqlx::query(
        "INSERT INTO job_schedules(id,action,schedule,next_run_at)
         SELECT id,action,jsonb_build_object('kind','interval','intervalSeconds',seconds),now()
         FROM unnest($1::uuid[], $2::text[], $3::integer[]) AS pending(id, action, seconds)
         WHERE NOT EXISTS (SELECT FROM job_schedules s WHERE s.action=pending.action)
         ON CONFLICT(action) DO NOTHING",
    )
    .bind(ids)
    .bind(&keys)
    .bind(intervals)
    .execute(&mut *tx)
    .await?;
    let now: DateTime<Utc> = sqlx::query_scalar("SELECT now()")
        .fetch_one(&mut *tx)
        .await?;
    let expired=sqlx::query("SELECT id,schedule FROM job_schedules WHERE action=ANY($1) AND NOT enabled AND disabled_until<=now() FOR UPDATE")
        .bind(&keys).fetch_all(&mut *tx).await?;
    for row in expired {
        let id: Uuid = row.try_get("id")?;
        let plan: Schedule = serde_json::from_value(row.try_get("schedule")?)?;
        sqlx::query("UPDATE job_schedules SET enabled=true,disable_reason=NULL,disabled_until=NULL,next_run_at=$1,version=version+1 WHERE id=$2")
            .bind(plan.next(now,now)?).bind(id).execute(&mut *tx).await?;
        audit(
            &mut tx,
            "system:scheduler",
            "jobs.schedule_resumed",
            &id.to_string(),
        )
        .await?;
    }
    let paused: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM worker_control WHERE id=1 AND paused)",
    )
    .fetch_one(&mut *tx)
    .await?;
    if !paused {
        let due=sqlx::query(concat!("WITH ", inspection_groups!(),
            "SELECT id,action,schedule,next_run_at,EXISTS(SELECT 1 FROM job_runs j WHERE j.action=s.action AND j.state IN('queued','running')) AS active,
            EXISTS(SELECT 1 FROM job_runs j WHERE j.state IN('queued','running') AND (starts_with(j.action,'updates.install.') OR starts_with(j.action,'updates.batch.') OR j.action=$3)) AS installing FROM job_schedules s WHERE enabled AND action=ANY($2) AND next_run_at<=now()
            AND NOT EXISTS (SELECT FROM inspection_groups g WHERE g.action=s.action)
            ORDER BY next_run_at,id LIMIT 50 FOR UPDATE OF s"))
            .bind(grouped).bind(&keys).bind(super::releases::tools::JOB).fetch_all(&mut *tx).await?;
        for row in due {
            let id: Uuid = row.try_get("id")?;
            let anchor: DateTime<Utc> = row.try_get("next_run_at")?;
            let (def, raw) = &entries[row.try_get::<&str, _>("action")?];
            let active: bool = row.try_get("active")?;
            // The automatic update check stays due while one runs or an install is in
            // flight. What it was brought forward for can be newer than the inventory a
            // running check read, and a round of installs then gets one check at its end.
            if def.key == "updates.automatic"
                && (active || row.try_get::<bool, _>("installing")?)
            {
                continue;
            }
            // Advance the normal schedule without creating a job for an operation
            // that the operator has not installed or approved on Edge yet.
            if !active
                && (def.key != super::security::STATUS
                    || super::security::setup_hint(&mut tx).await?.is_none())
            {
                let key = format!(
                    "schedule:{id}:{}",
                    anchor.to_rfc3339_opts(SecondsFormat::Millis, true)
                );
                if let Err(err) =
                    enqueue(&mut tx, def, raw, "system:scheduler", &key, json!({})).await
                {
                    if err.0 == axum::http::StatusCode::TOO_MANY_REQUESTS {
                        continue;
                    }
                    return Err(err);
                }
            }
            let plan: Schedule = serde_json::from_value(row.try_get("schedule")?)?;
            sqlx::query("UPDATE job_schedules SET next_run_at=$1 WHERE id=$2")
                .bind(plan.next(now, anchor)?)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

async fn dispatch(pool: &PgPool, claim: &Claim, days: i32) -> Result<(), Error> {
    match claim.action.as_str() {
        "homelab.automatic" => super::releases::automatic::run(pool, claim).await,
        action if action.starts_with("homelab.repair.") => {
            super::releases::repair::run(pool, claim).await
        }
        action if action.starts_with("homelab.prepare.") => {
            super::releases::preparation::run(pool, claim).await
        }
        "homelab.release" => {
            use super::releases::published;
            if let Some(version) = published::selection(&claim.payload)? {
                claim
                    .progress(
                        pool,
                        &format!(
                            "Checking pre-release {version} and its build evidence."
                        ),
                    )
                    .await?;
                let preview = published::collect(Some(version)).await?;
                collectors::store(pool, claim, "homelab.prerelease", preview).await?;
                claim.summary(&format!("Checked pre-release {version}."))
            } else {
                claim
                    .progress(pool, "Reading the stable release and recent pre-releases.")
                    .await?;
                collectors::store(
                    pool,
                    claim,
                    "homelab.release",
                    published::overview().await?,
                )
                .await?;
                claim.summary("Published release inventory refreshed.")
            }
        }
        action
            if action.starts_with("maintenance.restart.")
                || action.starts_with("maintenance.reported.") =>
        {
            super::maintenance::restart::run(pool, claim).await
        }
        action if action.starts_with(INSPECTION_PREFIX) => {
            super::maintenance::worker::inspect(
                pool,
                claim,
                &action[INSPECTION_PREFIX.len()..],
            )
            .await
        }
        action if action.starts_with("updates.restart.") => {
            super::maintenance::worker::inspect_source(
                pool,
                claim,
                &action["updates.restart.".len()..],
            )
            .await
        }
        "applications.discover" => {
            super::applications::worker::discover(pool, claim).await
        }
        "applications.start" | "applications.stop" | "applications.restart" => {
            super::applications::worker::lifecycle(pool, claim).await
        }
        super::security::STATUS => super::security::collect(pool, claim).await,
        super::editor::JOB => super::editor::sync(pool, claim).await,
        super::cloudflare::JOB => super::cloudflare::check(pool, claim).await,
        "homelab.dependencies" => {
            super::empty(&claim.payload)?;
            let observation = super::dependencies::collect(pool, claim).await?;
            observation.report(claim)?;
            collectors::store(
                pool,
                claim,
                "homelab.dependencies",
                serde_json::to_value(observation)?,
            )
            .await
        }
        "updates.automatic" | "updates.apt-continue" => {
            super::updates::automatic::run(pool, claim).await
        }
        "updates.releases" => super::updates::checker::run(pool, claim).await,
        "configuration.inspect" => {
            super::updates::configuration::inspect(pool, claim).await
        }
        "system.retention" => {
            super::empty(&claim.payload)?;
            retention::run(pool, claim, days).await
        }
        _ => collectors::run(pool, claim).await,
    }
}

#[tracing::instrument(name = "job", skip_all, fields(job_id = %claim.id, action = %claim.action))]
async fn execute(
    pool: PgPool,
    claim: Claim,
    days: i32,
    mut stop: watch::Receiver<bool>,
    metrics: health::Job,
) -> Result<(), Error> {
    const LEASE: Duration = Duration::from_secs(30);
    const EVERY: Duration = Duration::from_secs(5);
    // Claiming can wait on a lock for longer than the lease it sets. Ownership is therefore
    // confirmed by a renewal before any work starts, and the clock runs from that renewal.
    // A stall here must not hold up shutdown, which waits for every lane.
    let clock = if *stop.borrow() {
        None
    } else {
        tokio::select! {
            biased;
            _=stop.changed()=>None,
            clock=async {
                match crate::LeaseClock::confirm(LEASE, EVERY, claim.renew(&pool)).await? {
                    Some(clock) => clock.begin(EVERY, claim.begin(&pool)).await,
                    None => Ok(None),
                }
            }=>clock?,
        }
    };
    let owned = clock.is_some();
    // The handler never started, so the job goes back to the queue without using an attempt.
    // A cancelled or already lost claim is left to the settlement below.
    if !owned {
        // Shutdown waits for every lane, so a release that is itself stalled is given up soon
        // after the stop. The lease then expires and the job is recovered like any abandoned one.
        let stopped = async {
            let _ = stop.wait_for(|stop| *stop).await;
            tokio::time::sleep(Duration::from_secs(5)).await;
        };
        let released = tokio::select! {
            released=claim.release(&pool)=>released?,
            _=stopped=>{
                tracing::warn!("Job was left to lease recovery during shutdown");
                return Ok(());
            }
        };
        if released {
            // A job set aside for shutdown is simply back in the queue. Otherwise it is
            // reported, so a one-shot worker does not exit as if the job had run.
            if *stop.borrow() {
                return Ok(());
            }
            return Err(Error::conflict(
                "Ownership of the job could not be confirmed, so it was returned to the queue.",
            ));
        }
    }
    // A failed renewal is retried only while the lease is still known to be valid, however
    // long the attempt itself took. Otherwise the job is interrupted before another worker
    // can claim it.
    let renew = async {
        let Some(mut clock) = clock else { return };
        loop {
            tokio::time::sleep(EVERY).await;
            let sent = Instant::now();
            match tokio::time::timeout(clock.remaining(), claim.renew(&pool)).await {
                Ok(Ok(true)) => clock.renewed(sent),
                Ok(Err(error)) if error.transient() => {
                    tracing::warn!(error = %error.1, "Lease renewal will retry")
                }
                Ok(Ok(false)) | Ok(Err(_)) | Err(_) => return,
            }
            if !clock.outlasts(EVERY) {
                return;
            }
        }
    };
    let run = async {
        if claim.action == "backups.control" {
            backups::control::run(&pool, &claim).await
        } else if claim.action == super::security::CONTROL {
            super::security::run(&pool, &claim).await
        } else if claim.action == super::releases::tools::JOB {
            super::releases::tools::run(&pool, &claim).await
        } else if claim.action.starts_with("updates.install.") {
            super::updates::worker::install(&pool, &claim).await
        } else if claim.action.starts_with("updates.batch.") {
            super::updates::worker::bulk::run(&pool, &claim).await
        } else if claim.action.starts_with("configuration.apply.") {
            super::updates::configuration::apply(&pool, &claim).await
        } else {
            dispatch(&pool, &claim, days)
                .await
                .map(|()| Completion::Succeeded)
        }
    };
    // Dropping the handler rolls back its current transaction before settlement tries to lock the run.
    let outcome = if !owned || *stop.borrow() {
        Completion::Interrupted
    } else {
        tokio::select! {
            biased;
            _=stop.changed()=>Completion::Interrupted,
            _=tokio::time::sleep(Duration::from_millis(claim.timeout_ms.max(1) as u64))=>Completion::TimedOut,
            _=renew=>Completion::Interrupted,
            result=run=>result.unwrap_or_else(|error|{
                tracing::error!(error = %error.1, "Job attempt failed");
                Completion::Failed
            })
        }
    };
    metrics.complete(outcome.name());
    let settled = claim.settle(&pool, outcome).await?;
    if !owned && settled.is_none() && !*stop.borrow() {
        // The claim was lost before the handler started, and whoever recovered it has queued
        // the job again. It is reported, so a one-shot worker does not exit as if it had run.
        return Err(Error::conflict(
            "Ownership of the job was lost before it started.",
        ));
    }
    outcome.log_settlement(settled);
    Ok(())
}

async fn heartbeat(pool: &PgPool, id: Uuid) -> Result<(), Error> {
    let result=sqlx::query("UPDATE workers SET heartbeat_at=now(),deployment_drained_for=CASE WHEN NOT EXISTS(SELECT 1 FROM job_runs WHERE worker_id=$1 AND state='running') THEN (SELECT id FROM (SELECT id FROM release_deployments WHERE finished_at IS NULL UNION ALL SELECT (value->>'id')::uuid FROM operation_snapshots WHERE key='maintenance.proxmox.active') maintenance LIMIT 1) END WHERE id=$1 AND NOT draining")
        .bind(id).execute(pool).await?;
    if result.rows_affected() != 1 {
        return Err(Error::conflict("Worker registration expired."));
    }
    Ok(())
}

struct WorkerSettings {
    capacity: i32,
    retention_days: i32,
}
async fn lanes(
    pool: &PgPool,
    id: Uuid,
    entries: &Registry,
    WorkerSettings {
        capacity,
        retention_days: days,
    }: WorkerSettings,
    mut shutdown: watch::Receiver<bool>,
    once: bool,
    health: &health::Health,
) -> Result<(), Error> {
    let (stop, _) = watch::channel(false);
    let mut running = JoinSet::<Result<(), Error>>::new();
    let keys: Vec<_> = entries.keys().cloned().collect();
    let grouped = super::maintenance::checks::groups()?;
    let mut poll = tokio::time::interval(Duration::from_millis(500));
    poll.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut next_control = Instant::now();
    let mut next_integration_check = Instant::now();
    let mut startup = true;
    let mut accepting = true;
    // A one-shot worker reports every failure. A serving worker rides out a short database outage.
    let mut tolerance =
        crate::Tolerance::new(Duration::from_secs(if once { 0 } else { 120 }));
    let mut failed: Option<Error> = None;
    let result: Result<(), Error> = async {
        loop {
            if *shutdown.borrow() || (!accepting && running.is_empty()) { return Ok(()); }
            tokio::select! {
                biased;
                _ = shutdown.changed() => return Ok(()),
                Some(done) = running.join_next(), if !running.is_empty() => {
                    let outcome = done.map_err(|_|Error::conflict("A worker lane terminated."))?;
                    // A job that did not start is back in the queue, and one that could not be
                    // settled is recovered when its lease expires.
                    // A one-shot worker reports its first failure after the other jobs have
                    // finished, so one job that did not start does not interrupt the others.
                    match outcome {
                        Err(error) if once && !error.permanent() => { failed.get_or_insert(error); }
                        Err(error) if !once && !error.permanent() => tracing::error!(error = %error.1, "A job did not finish"),
                        outcome => outcome?,
                    }
                }
                _ = poll.tick() => {
                    let started = std::time::Instant::now();
                    let pass: Result<(), Error> = async {
                    if Instant::now() >= next_control {
                        heartbeat(pool, id).await?;
                        if accepting {
                            schedule(pool, entries, &grouped).await?;
                            if Instant::now() >= next_integration_check {
                                if let Some((job,raw))=entries.get(super::editor::JOB) {
                                    super::editor::reconcile(pool,job,raw).await?;
                                }
                                let definition = &entries["homelab.dependencies"].0;
                                if super::dependencies::reconcile(pool, definition, startup).await? { startup = false; }
                                next_integration_check = Instant::now() + Duration::from_secs(30);
                            }
                        }
                        health.refresh(pool,&keys,&grouped).await?;
                        next_control = Instant::now() + Duration::from_secs(5);
                    }
                    if !accepting { return Ok(()); }
                    // The locked claim query enforces both total and general capacity.
                    // A free slot has no identity. Once no eligible work remains, stop polling.
                    while running.len() < capacity as usize {
                        let Some(job) = claims::claim(pool, id, &keys).await? else { break };
                        running.spawn(execute(pool.clone(), job, days, stop.subscribe(), health.start_job()));
                    }
                    accepting = !once;
                    Ok(())
                    }.await;
                    tolerance.check("Worker control pass", started, pass)?;
                }
            }
        }
    }.await;
    health.drain();
    stop.send_replace(true);
    let mut result = result.and(failed.map_or(Ok(()), Err));
    while let Some(done) = running.join_next().await {
        let settled = done
            .map_err(|_| Error::conflict("A worker lane terminated."))
            .and_then(|outcome| outcome);
        if result.is_ok() {
            result = settled;
        }
    }
    result
}

/// Retain the last registered actions for queue admission during a complete worker outage.
async fn remember_catalog(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
) -> Result<(), Error> {
    sqlx::query(with_worker_catalog!(
        "INSERT INTO operation_snapshots(key,value,captured_at)
         SELECT 'worker.catalog',jsonb_object_agg(d.key,d.value ORDER BY w.started_at,w.id),now()
         FROM live_catalogs w CROSS JOIN LATERAL jsonb_each(w.value) d
         HAVING count(*)>0
         ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at"
    ))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

/// Run the registered handlers and scheduling clock until shutdown. A single cycle also waits for its claims.
pub(crate) async fn run(
    pool: PgPool,
    shutdown: watch::Receiver<bool>,
    once: bool,
) -> Result<(), Error> {
    let capacity = configured_number("HOMELAB_DASHBOARD_WORKER_CONCURRENCY", 3, 16)?;
    let days = configured_number("HOMELAB_DASHBOARD_JOB_RETENTION_DAYS", 30, 365)?;
    let entries = registry()?;
    let health = health::Health::start(once).await?;
    #[cfg(unix)]
    let _requests = super::security::requests::listen(once);
    let catalog: Value = entries
        .iter()
        .map(|(k, (_, v))| (k.clone(), json!(v)))
        .collect();
    let id = Uuid::now_v7();
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('worker.catalog:' || $1,$2,now())")
        .bind(id.to_string()).bind(catalog).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO workers(id,version,heartbeat_at,capacity,reserved_capacity,deployment_protocol) VALUES($1,$2,now(),$3,$4,1)")
        .bind(id).bind(env!("CARGO_PKG_VERSION")).bind(capacity).bind(i32::from(capacity>1)).execute(&mut *tx).await?;
    remember_catalog(&mut tx).await?;
    tx.commit().await?;
    let settings = WorkerSettings {
        capacity,
        retention_days: days,
    };
    let deploy = super::releases::coordinator::run(&pool, id, shutdown.clone(), once);
    let maintenance =
        super::maintenance::coordinator::run(&pool, shutdown.clone(), once, &entries);
    let delivery = super::delivery::run(&pool, shutdown.clone(), once);
    let lanes = lanes(&pool, id, &entries, settings, shutdown, once, &health);
    let result = tokio::try_join!(lanes, deploy, maintenance, delivery).map(|_| ());
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    sqlx::query("UPDATE workers SET draining=true,heartbeat_at=now() WHERE id=$1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    sqlx::query("WITH retired AS (DELETE FROM workers w WHERE id=$1 AND draining AND NOT EXISTS(SELECT FROM job_runs WHERE worker_id=w.id AND state='running') RETURNING id)
        DELETE FROM operation_snapshots WHERE key IN (SELECT 'worker.catalog:' || id::text FROM retired)").bind(id).execute(&mut *tx).await?;
    remember_catalog(&mut tx).await?;
    tx.commit().await?;
    result
}
