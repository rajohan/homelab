use super::{
    leases::{self, Claim, Outcome},
    timer,
};
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        codex::{Reply, Runtime},
    },
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use sqlx::PgPool;
use std::time::Duration;
use tokio::sync::mpsc;
use uuid::Uuid;

async fn execute(pool: &PgPool, runtime: &Runtime, claim: Claim) -> Result<(), Error> {
    let mut reply = Reply::default();
    const LEASE: Duration = Duration::from_secs(30);
    const EVERY: Duration = Duration::from_secs(8);
    // Claiming can wait on a lock for longer than the lease it sets. Ownership is therefore
    // confirmed by a renewal before the turn starts, and the clock runs from that renewal.
    // The same statement restarts the run's budget. The database applies it no earlier than
    // it was sent, so a timer counted from here ends before access to tools does.
    let confirming = tokio::time::Instant::now();
    let clock = crate::LeaseClock::confirm(LEASE, EVERY, claim.confirm(pool)).await?;
    let outcome = if let Some(mut clock) = clock {
        let turn =
            crate::mira::github::with_cache(runtime.report(pool, &claim, &mut reply));
        tokio::pin!(turn);
        let deadline = async {
            if claim.budget == 0 {
                std::future::pending::<()>().await
            } else {
                tokio::time::sleep_until(confirming + Duration::from_secs(claim.budget))
                    .await
            }
        };
        tokio::pin!(deadline);
        // The lease is renewed beside the turn, so a renewal that waits on the turn's own
        // transaction cannot stall it. A failed attempt is retried only while the lease is
        // still known to be valid, however long the attempt itself took.
        let lease = async {
            let mut renew = timer(EVERY.as_secs());
            loop {
                renew.tick().await;
                let sent = tokio::time::Instant::now();
                // The renewal counts even when the check after it fails: the database has
                // extended the lease, and the next attempt is measured against that.
                let mut renewed = false;
                let attempt = async {
                    if !claim.renew(pool).await? {
                        return Ok(false);
                    }
                    renewed = true;
                    RunPrincipal::check_lease(pool, claim.id, claim.token).await?;
                    Ok::<_, Error>(true)
                };
                let checked = tokio::time::timeout(clock.remaining(), attempt).await;
                if renewed {
                    clock.renewed(sent);
                }
                match checked {
                    Ok(Ok(true)) => {}
                    Ok(Err(error)) if error.transient() => eprintln!(
                        "Mira run {} lease renewal will retry: {}",
                        claim.id, error.1
                    ),
                    Err(_) if renewed => eprintln!(
                        "Mira run {} lease check took too long and will be repeated.",
                        claim.id
                    ),
                    // The lease was lost, the run was stopped, or the attempt outlived the lease.
                    Ok(Ok(false)) | Ok(Err(_)) | Err(_) => return,
                }
                if !clock.outlasts(EVERY) {
                    return;
                }
            }
        };
        tokio::pin!(lease);
        tokio::select! {
            result=&mut turn=>result.unwrap_or_else(|error|{
                eprintln!("Mira run {} ended without a known outcome: {}", claim.id, error.1);
                Outcome::Unknown
            }),
            _=&mut deadline=>Outcome::TimedOut,
            _=&mut lease=>Outcome::Stopped,
        }
    } else if claim.release(pool).await? {
        // The turn never started, so the run goes back to the queue with nothing to report.
        return Ok(());
    } else {
        Outcome::Stopped
    };
    let (text, parts) = reply.snapshot();
    claim
        .finish(pool, outcome, &text, &parts, &reply.published_text())
        .await
}

/// Reconcile leases, advance schedules and claim up to `capacity` runs. Each claim is handed
/// over as soon as it is made: its lease is already running, and the next claim may wait on a
/// lock for longer than that lease.
async fn admit(
    pool: &PgPool,
    worker: Uuid,
    capacity: usize,
    claimed: &mpsc::UnboundedSender<Claim>,
) -> Result<(), Error> {
    leases::reconcile(pool).await?;
    crate::mira::automations::tick(pool).await?;
    let mut count = 0;
    for lane in ["foreground", "general"] {
        while count < capacity {
            let Some(claim) = leases::claim(pool, worker, lane).await? else {
                break;
            };
            count += 1;
            // The receiver lives as long as the runner that drives this future.
            let _ = claimed.send(claim);
        }
    }
    Ok(())
}

/// A run that could not be settled is reconciled once its lease expires, so only a one-shot
/// executor treats that as fatal. A permanent fault is fatal either way: it would repeat.
fn settled(result: Result<(), Error>, once: bool) -> Result<(), Error> {
    match result {
        Err(error) if !once && !error.permanent() => {
            eprintln!("Mira run could not be settled: {}", error.1);
            Ok(())
        }
        result => result,
    }
}

pub(super) async fn run(
    pool: &PgPool,
    runtime: &Runtime,
    worker: Uuid,
    once: bool,
) -> Result<(), Error> {
    let mut pending = FuturesUnordered::new();
    let mut poll = timer(1);
    let mut tolerance = crate::Tolerance::new(Duration::from_secs(120));
    let (claimed, mut claims) = mpsc::unbounded_channel();
    loop {
        tokio::select! {
            _=poll.tick()=>{},
            Some(result)=pending.next(),if !pending.is_empty()=>{
                settled(result,once)?;
                continue
            }
        }
        // Runs stay polled during admission: a finishing run holds its owner's controls lock, which
        // the scheduler waits for, and it can release that lock only while it is being driven.
        let started = std::time::Instant::now();
        let admitted = {
            let capacity = 8usize.saturating_sub(pending.len());
            let admission = admit(pool, worker, capacity, &claimed);
            tokio::pin!(admission);
            loop {
                tokio::select! {
                    admitted=&mut admission=>break admitted,
                    Some(claim)=claims.recv()=>pending.push(execute(pool,runtime,claim)),
                    Some(result)=pending.next(),if !pending.is_empty()=>settled(result,once)?,
                }
            }
        };
        while let Ok(claim) = claims.try_recv() {
            pending.push(execute(pool, runtime, claim))
        }
        if once {
            admitted?;
            while let Some(result) = pending.next().await {
                result?
            }
            return Ok(());
        }
        tolerance.check("Mira run admission", started, admitted)?;
    }
}
