//! Dedicated Main executor. Only this process receives the local Engine socket.
mod journal;
mod workspace;
use super::{
    activity,
    automations::controls::main_binding::{self, Target},
};
use crate::{
    Error,
    attachments::{self, FileIdentity, Reservations},
};
use homelab_workspace::{
    check::{Input, Outcome},
    engine::{CheckStream, ContainerKind, Creation, Engine},
};
use journal::Job;
use serde_json::json;
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use tokio::time::{self, MissedTickBehavior};
use uuid::Uuid;
/// How long a claim or renewal in `journal` holds a job's lease.
const LEASE: Duration = Duration::from_secs(90);
/// How often a running check renews its lease.
const RENEW_EVERY: Duration = Duration::from_secs(2);

fn expired() -> Error {
    Error::conflict("The local code lease could not be renewed in time.")
}

fn unavailable(_: std::io::Error) -> Error {
    Error::precondition(
        "The Main code container or isolated network could not be verified.",
    )
}

async fn execute(pool: &PgPool, engine: &Engine, job: &Job) -> Result<Outcome, Error> {
    let image = &job.binding.image_id;
    let slot = &job.binding.egress;
    let request = job.content.fixed(job.id)?;
    let input = if let Some(f) = job.content.inputs.first() {
        let (_, bytes) = attachments::read(pool, &job.binding.owner, f.id).await?;
        Some(
            String::from_utf8(bytes)
                .map_err(|_| Error::bad("The selected input is not UTF-8."))?,
        )
    } else {
        None
    };
    request
        .validate_input(input.as_deref().map(str::as_bytes))
        .map_err(Error::bad)?;
    let input = Input { request, input };
    // Confirm the lease before the container exists, so a renewal that never answers cannot
    // leave a check running. The clock then bounds every later renewal.
    let renewal = async { job.renew(pool).await.map(|()| true) };
    let Some(mut clock) = crate::LeaseClock::confirm(LEASE, RENEW_EVERY, renewal).await?
    else {
        return Err(expired());
    };
    engine
        .verify_slot(slot, None, None)
        .await
        .map_err(unavailable)?;
    job.phase(pool, "admitted", "creating", None, false, true)
        .await?;
    let id = match engine
        .create_check(job.id, image, slot)
        .await
        .map_err(unavailable)?
    {
        Creation::Created(id) => id,
        Creation::Rejected => {
            job.phase(pool, "creating", "creating", None, true, false)
                .await?;
            return Err(Error::precondition("Main rejected container creation."));
        }
    };
    job.phase(pool, "creating", "created", Some(&id), true, false)
        .await?;
    let container = engine.container(ContainerKind::Code, job.id, image);
    let stream = container.attach(&id).await.map_err(unavailable)?;
    job.phase(pool, "created", "executing", None, false, true)
        .await?;
    container.start(&id).await.map_err(unavailable)?;
    engine
        .verify_slot(slot, Some(&id), None)
        .await
        .map_err(unavailable)?;
    let receiving = CheckStream::from(stream).execute(&input);
    let monitor = async {
        let mut tick = time::interval_at(time::Instant::now() + RENEW_EVERY, RENEW_EVERY);
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        // Other Mira work can hold the owner's controls lock for longer than a renewal waits
        // for it. A renewal that fails that way is retried. Neither a renewal nor the
        // container check after it runs past the lease from the last renewal that succeeded,
        // and the lease must outlast the wait for the next renewal.
        loop {
            tick.tick().await;
            let sent = time::Instant::now();
            match time::timeout(clock.remaining(), job.renew(pool)).await {
                Ok(Ok(())) => clock.renewed(sent),
                Ok(Err(error)) if error.transient() => {
                    tracing::warn!(error = %error.1, "Code job lease renewal will retry");
                }
                Ok(Err(error)) => return Err(error),
                Err(_) => return Err(expired()),
            }
            let verified = container.verify_check_output(slot, &id);
            match time::timeout(clock.remaining(), verified).await {
                Ok(result) => result.map_err(unavailable)?,
                Err(_) => return Err(expired()),
            }
            if !clock.outlasts(RENEW_EVERY) {
                return Err(expired());
            }
        }
    };
    let finished = tokio::select! {
        biased;
        result = receiving => result.map_err(unavailable),
        error = monitor => error,
    };
    let outcome = match finished {
        Ok(outcome) => outcome,
        Err(error) => {
            // The result can no longer be used, so stop the check now. Cleanup removes the
            // container as well, but it records each step in the database first, and the
            // database may be what failed.
            if container.remove(&id).await.is_err() {
                tracing::warn!("A code check that failed could not be removed yet");
            }
            return Err(error);
        }
    };
    container
        .verify_check_output(slot, &id)
        .await
        .map_err(unavailable)?;
    Ok(outcome)
}
async fn cleanup(pool: &PgPool, engine: &Engine, job: &Job) -> Result<(), Error> {
    let Some((id, settled)) = job.cleaning(pool).await? else {
        return Ok(());
    };
    let image = &job.binding.image_id;
    let container = engine.container(ContainerKind::Code, job.id, image);
    let found = container
        .inspect(id.as_deref())
        .await
        .map_err(unavailable)?;
    if let Some(found) = found {
        job.phase(pool, "cleaning", "cleaning", Some(&found), true, false)
            .await?;
        container.remove(&found).await.map_err(unavailable)?;
    } else if id.is_none() && !settled {
        return Err(Error::conflict("Container creation is still uncertain."));
    }
    job.cleaned(pool).await
}

async fn store(
    pool: &PgPool,
    job: &Job,
    outcome: Outcome,
    reservations: &mut Reservations<'_>,
) -> Result<(), Error> {
    let owner = &job.binding.owner;
    let mut pending = Vec::new();
    for artifact in &outcome.files {
        pending.push(
            reservations
                .prepare(
                    owner,
                    FileIdentity::Generated(job.id),
                    artifact.name.clone(),
                    artifact.text.as_bytes(),
                )
                .await?,
        );
    }
    let log = outcome
        .files
        .iter()
        .find(|a| a.name == "check-log.txt")
        .map_or("", |a| a.text.as_str());
    let record = activity::record::command(
        "main",
        "/opt/homelab/check --stdio",
        log,
        Some(outcome.exit_code.into()),
    );
    let mut tx = journal::transaction(pool).await?;
    job.guard(&mut tx).await?;
    let mut files = Vec::new();
    for file in pending {
        let file = file.accept(&mut tx, "worker:main-code").await?;
        sqlx::query(
            "UPDATE mira_attachments SET work_job_id=$2 WHERE id=$1 AND owner=$3",
        )
        .bind(file.id)
        .bind(job.id)
        .bind(owner)
        .execute(&mut *tx)
        .await?;
        files.push(json!({"id":file.id,"name":file.name}));
    }
    let state = if outcome.exit_code == 0 {
        "completed"
    } else {
        "failed"
    };
    let saved=sqlx::query("UPDATE mira_code_jobs SET exit_code=$3,state=$4,outcome=$4,files=$5,phase='closed',message=NULL,version=version+1,updated_at=now() WHERE id=$1 AND lease_token=$2 AND phase='collecting' AND cleanup='confirmed' AND lease_expires_at>clock_timestamp()").bind(job.id).bind(job.token).bind(outcome.exit_code).bind(state).bind(json!(files)).execute(&mut *tx).await?;
    if saved.rows_affected() != 1 {
        return Err(Error::conflict("Local result collection changed."));
    }
    super::code_job::record_command(&mut tx, owner, job.id, record).await?;
    crate::event_as(
        &mut tx,
        owner,
        "worker:main-code",
        "code_jobs.finished",
        &job.id.to_string(),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}
async fn cycle(
    pool: &PgPool,
    engine: &Engine,
    target: &Target,
    stop: &mut tokio::sync::watch::Receiver<bool>,
) -> Result<(), Error> {
    let Some(job) = journal::claim(pool, target).await? else {
        return Ok(());
    };
    let result = if job.recovery {
        None
    } else {
        tokio::select! {
            biased;
            _=stop.wait_for(|s|*s)=>None,
            result=time::timeout(Duration::from_secs(650),execute(pool,engine,&job))=>result.ok().and_then(Result::ok),
        }
    };
    // Before creation, the job can safely return to review. Once creating is journaled it is never replayed.
    let reset = if result.is_none() && !job.recovery {
        sqlx::query("UPDATE mira_code_jobs SET state=CASE WHEN cancel_requested THEN 'cancelled' ELSE 'draft' END,outcome=CASE WHEN cancel_requested THEN 'cancelled' END,phase=CASE WHEN cancel_requested THEN 'closed' ELSE 'idle' END,cleanup='not_needed',approval_run_id=NULL,approved_at=NULL,control_version=NULL,started_at=NULL,deadline=NULL,retry_at=NULL,message='Local execution did not start. Review this job again.',version=version+1,updated_at=now() WHERE id=$1 AND lease_token=$2 AND lease_expires_at>clock_timestamp() AND state='running' AND phase='admitted' AND local_container_id IS NULL AND NOT local_creation_settled")
           .bind(job.id).bind(job.token).execute(pool).await.map(|r|r.rows_affected()==1).unwrap_or(false)
    } else {
        false
    };
    if !reset {
        let clean = cleanup(pool, engine, &job).await;
        let delivered = match (clean, result) {
            (Ok(()), Some(output)) => {
                let mut reservations = Reservations::new(pool);
                let result = store(pool, &job, output, &mut reservations).await;
                reservations.finish(result).await.is_ok()
            }
            _ => false,
        };
        if !delivered {
            job.interrupt(pool).await?;
        }
    }
    sqlx::query("UPDATE mira_code_jobs SET lease_token=NULL,lease_expires_at=NULL WHERE id=$1 AND lease_token=$2").bind(job.id).bind(job.token).execute(pool).await?;
    Ok(())
}
async fn heartbeat(pool: &PgPool, target: &Target, hash: &str) -> Result<String, Error> {
    let mut tx = journal::transaction(pool).await?;
    if let Some(old) = &target.release_previous_binding {
        let old = old.hash()?;
        if old != hash && super::automations::try_controls(&mut tx, &target.owner).await?
        {
            sqlx::query("UPDATE mira_switches SET binding_hash=$3,version=version+1,changed_at=now() WHERE owner=$1 AND key='code:main' AND binding_hash=$2").bind(&target.owner).bind(old).bind(hash).execute(&mut *tx).await?;
        }
    }
    let stamp=sqlx::query_scalar("INSERT INTO mira_integration_receivers(key,binding_hash,heartbeat_at) VALUES('code:main',$1,clock_timestamp()) ON CONFLICT(key) DO UPDATE SET binding_hash=EXCLUDED.binding_hash,heartbeat_at=EXCLUDED.heartbeat_at RETURNING heartbeat_at::text")
        .bind(hash).fetch_one(&mut *tx).await?;
    tx.commit().await?;
    Ok(stamp)
}
pub(crate) async fn serve(
    pool: &PgPool,
    once: bool,
    shutdown: impl Future<Output = ()>,
    pulse: Option<&super::host::Pulse>,
) -> Result<(), Error> {
    let target = main_binding::configured()?
        .ok_or_else(|| Error::precondition("Main code execution is not configured."))?;
    let host = super::browser_host::configuration()?;
    host.check_slot(target.host_id, &target.egress)
        .map_err(unavailable)?;
    let engine = Engine::local(&host.socket_path).map_err(unavailable)?;
    let hash = target.hash()?;
    let mut lock = pool.acquire().await?.detach();
    let exclusive = sqlx::query_scalar::<_, bool>(
        "SELECT pg_try_advisory_lock(hashtextextended('homelab:mira:code-host:'||$1,0))",
    )
    .bind(target.host_id.to_string())
    .fetch_one(&mut lock)
    .await?;
    if !exclusive {
        return Err(Error::conflict("This Main code host is already running."));
    }
    let target = Arc::new(target);
    let slot = Arc::new(tokio::sync::Semaphore::new(1));
    let broker = if once {
        None
    } else {
        Some(
            workspace::Broker::bind(
                pool.clone(),
                target.clone(),
                hash.clone(),
                engine.clone(),
                slot.clone(),
            )
            .await
            .map_err(unavailable)?,
        )
    };
    let mut stamp = heartbeat(pool, &target, &hash).await?;
    if let Some(pulse) = pulse {
        pulse.send_replace(Some(std::time::Instant::now()));
    }
    let result: Result<(), Error> = {
        let (stop, mut stopped) = tokio::sync::watch::channel(false);
        let mut broker_stop = stop.subscribe();
        let workspace = async {
            if let Some(broker) = broker {
                broker.serve(broker_stop).await.map_err(unavailable)
            } else {
                let _ = broker_stop.wait_for(|s| *s).await;
                Ok(())
            }
        };
        let work = async {
            loop {
                // Checks and workspace bootstraps queue for the network slot in turn, so
                // neither waits behind the other for long.
                let network = tokio::select! {
                    biased;
                    _ = stopped.wait_for(|s| *s) => return Ok(()),
                    network = slot.acquire() => network,
                };
                if network.is_ok() {
                    cycle(pool, &engine, &target, &mut stopped).await?;
                }
                drop(network);
                if once {
                    return Ok(());
                }
                time::sleep(Duration::from_millis(500)).await;
            }
        };
        let keep = async {
            loop {
                time::sleep(Duration::from_secs(5)).await;
                sqlx::query("SELECT 1").execute(&mut lock).await?;
                stamp = heartbeat(pool, &target, &hash).await?;
                if let Some(pulse) = pulse {
                    pulse.send_replace(Some(std::time::Instant::now()));
                }
            }
        };
        tokio::pin!(work, keep, workspace);
        let (result, work_finished, workspace_finished) = tokio::select! {
            result=&mut work=>(result,true,false),
            result=&mut keep=>(result,false,false),
            result=&mut workspace=>(result,false,true),
            _=shutdown=>(Ok(()),false,false),
        };
        stop.send_replace(true);
        if !work_finished {
            work.await?;
        }
        if !workspace_finished {
            workspace.await?;
        }
        result
    };
    sqlx::query("UPDATE mira_integration_receivers SET binding_hash=NULL WHERE key='code:main' AND binding_hash=$1 AND heartbeat_at=$2::text::timestamptz").bind(&hash).bind(stamp).execute(pool).await?;
    result
}
