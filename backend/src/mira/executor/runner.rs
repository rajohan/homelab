use super::{
    fallback,
    leases::{self, Claim, Outcome},
    timer,
};
use crate::{
    Error,
    mira::{
        authority::RunPrincipal,
        flows,
        runtime::{Reply, Runtime, workspace},
    },
};
use futures_util::{StreamExt, stream::FuturesUnordered};
use sqlx::PgPool;
use std::{
    sync::atomic::{AtomicUsize, Ordering},
    time::Duration,
};
use tokio::sync::mpsc;
use uuid::Uuid;

/// Each provider invocation starts a fresh session for an automated run.
/// Keep the existing deadline. Do not give the second session the personal
/// reply or replay the first session on a provider failure.
async fn review_knowledge(
    pool: &PgPool,
    runtime: &impl Runtime,
    principal: &RunPrincipal,
    claim: &Claim,
    reply: &mut Reply,
) -> Result<Outcome, Error> {
    let Some(review) =
        crate::mira::knowledge::review_claim(pool, claim, principal).await?
    else {
        return Ok(Outcome::Completed);
    };
    let mut shared = Reply::new(false);
    let result = runtime.report(pool, &review, &mut shared).await;
    if let Some(reason) = shared.unavailable {
        return Ok(Outcome::Unavailable(format!(
            "Knowledge review could not finish ({}).",
            reason.text()
        )));
    }
    let outcome = result?;
    if matches!(outcome, Outcome::Completed) {
        if shared.published_text().trim().is_empty() {
            return Ok(Outcome::Failed);
        }
        reply.append_review(shared)?;
    }
    Ok(outcome)
}

#[tracing::instrument(name = "mira_run", skip_all, fields(run_id = %claim.id))]
async fn execute(
    pool: &PgPool,
    runtime: &impl Runtime,
    claim: Claim,
) -> Result<(), Error> {
    let mut reply = Reply::new(claim.needs_title());
    const LEASE: Duration = Duration::from_secs(30);
    const EVERY: Duration = Duration::from_secs(8);
    // Claiming can wait on a lock for longer than the lease it sets. Ownership is therefore
    // confirmed by a renewal before the turn starts, and the clock runs from that renewal.
    // The start is then recorded, which also starts the run's budget. The database applies
    // that no earlier than it was sent, so a timer counted from here ends before access to
    // tools does.
    let clock = crate::LeaseClock::confirm(LEASE, EVERY, claim.renew(pool)).await?;
    let confirming = tokio::time::Instant::now();
    let mut budget = None;
    let clock = match clock {
        Some(clock) => clock.begin(EVERY, claim.begin(pool, &mut budget)).await?,
        None => None,
    };
    let outcome = if let Some(mut clock) = clock {
        // A model that cannot run the work, before it did any, hands the run to the next
        // of its fallback models within the same budget.
        let turn = crate::mira::github::with_cache(async {
            let principal = RunPrincipal::load(pool, &claim).await?;
            if claim.maintenance
                && let Some(outcome) = claim.start_maintenance(pool).await?
            {
                return Ok(outcome);
            }
            if let Some(outcome) = Box::pin(super::computer::navigate(
                pool, &claim, &principal, &mut reply,
            ))
            .await?
            {
                return Ok(outcome);
            }
            // Keep one checkout through work, review, corrections and fallback.
            // A delegated editor can join it but cannot issue a publication.
            let tree = workspace::Worktree::for_run(pool, &claim, &principal).await?;
            let outcome = workspace::CURRENT
                .scope(
                    tree.clone(),
                    Box::pin(flows::coordinate(
                        pool,
                        runtime,
                        &principal,
                        &claim,
                        async |mut attempt: Claim| {
                            let mut session = super::collaboration::Session::default();
                            loop {
                                let result = session
                                    .run(
                                        pool,
                                        runtime,
                                        &attempt,
                                        &mut reply,
                                        budget.map(|time| confirming + time),
                                    )
                                    .await;
                                let Some(reason) = reply.unavailable.take() else {
                                    if attempt.kind == "memory"
                                        && matches!(result, Ok(Outcome::Completed))
                                        && !reply.published_text().trim().is_empty()
                                    {
                                        return Box::pin(review_knowledge(
                                            pool, runtime, &principal, &attempt,
                                            &mut reply,
                                        ))
                                        .await;
                                    }
                                    return result;
                                };
                                let paired =
                                    attempt.settings["collaborationModel"].is_string();
                                if !paired && reply.parts_len() > 0 {
                                    return result;
                                }
                                match fallback::next(
                                    pool,
                                    &mut attempt,
                                    reason,
                                    &session.unavailable,
                                )
                                .await?
                                {
                                    fallback::Next::Continue => {
                                        if paired {
                                            attempt.handoff = Some(
                                                session
                                                    .handoff(pool, &attempt, &reply)
                                                    .await?,
                                            );
                                            reply = Reply::new(attempt.needs_title());
                                        }
                                    }
                                    fallback::Next::Exhausted(message) => {
                                        return Ok(Outcome::Unavailable(message));
                                    }
                                    fallback::Next::Stay => return result,
                                }
                            }
                        },
                    )),
                )
                .await;
            if let Some(tree) = tree
                && tree.release().await.is_err()
            {
                tracing::warn!("Main did not confirm workspace cleanup for the run");
            }
            outcome
        });
        tokio::pin!(turn);
        let deadline = async {
            match budget {
                Some(remaining) => tokio::time::sleep_until(confirming + remaining).await,
                None => std::future::pending::<()>().await,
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
                    Ok(Err(error)) if error.transient() => {
                        tracing::warn!(error = %error.1, "Lease renewal will retry")
                    }
                    Err(_) if renewed => {
                        tracing::warn!("Lease check took too long and will be repeated")
                    }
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
                tracing::error!(error = %error.1, "Run ended without a known outcome");
                Outcome::Unknown
            }),
            _=&mut deadline=>Outcome::TimedOut,
            _=&mut lease=>Outcome::Stopped,
        }
    } else if claim.release(pool).await? {
        // The turn never started, so the run is back in the queue with no outcome to record.
        // It is still reported: a one-shot executor must not exit as if the run had happened.
        return Err(Error::conflict(
            "Ownership of the run could not be confirmed, so it was returned to the queue.",
        ));
    } else {
        Outcome::Stopped
    };
    claim.finish(pool, outcome, &reply).await
}

/// Run a claim and keep `assignments` at the number of delegated assignments under way.
/// They run beside the executor's capacity, so they must not be counted against it.
fn counted<'a>(
    pool: &'a PgPool,
    runtime: &'a impl Runtime,
    claim: Claim,
    assignments: &'a AtomicUsize,
) -> impl Future<Output = Result<(), Error>> + 'a {
    let delegated = claim.delegated;
    if delegated {
        assignments.fetch_add(1, Ordering::Relaxed);
    }
    async move {
        let result = execute(pool, runtime, claim).await;
        if delegated {
            assignments.fetch_sub(1, Ordering::Relaxed);
        }
        result
    }
}

/// Reconcile leases, advance schedules and claim up to `capacity` runs. Each claim is handed
/// over as soon as it is made: its lease is already running, and the next claim may wait on a
/// lock for longer than that lease.
async fn admit(
    pool: &PgPool,
    worker: Uuid,
    capacity: usize,
    foreground_only: bool,
    claimed: &mpsc::UnboundedSender<Claim>,
) -> Result<(), Error> {
    // A computer hint may advance one normal foreground claim. Keep queue order
    // and capacity. Never tick schedules or steal a reserved slot on a hint.
    if foreground_only {
        if capacity > 0
            && let Some(claim) = leases::claim(pool, worker, "foreground").await?
        {
            let _ = claimed.send(claim);
        }
        return Ok(());
    }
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
    // Assignments do not count against `capacity`: the runs that wait for them fill it.
    for lane in ["delegated", "delegated:2", "delegated:3"] {
        while let Some(claim) = leases::claim(pool, worker, lane).await? {
            let _ = claimed.send(claim);
        }
    }
    Ok(())
}

/// A run that did not start is back in the queue, and one that could not be settled is
/// reconciled once its lease expires, so only a one-shot executor treats either as fatal.
/// A permanent fault is fatal either way: it would repeat. A one-shot executor keeps its
/// first failure in `failed` and reports it after the other runs have finished, so one run
/// that did not start does not cut the others short.
fn settled(
    result: Result<(), Error>,
    once: bool,
    failed: &mut Option<Error>,
) -> Result<(), Error> {
    match result {
        Err(error) if once => {
            failed.get_or_insert(error);
            Ok(())
        }
        Err(error) if !error.permanent() => {
            tracing::error!(error = %error.1, "Mira run did not finish");
            Ok(())
        }
        result => result,
    }
}

pub(super) async fn run(
    pool: &PgPool,
    runtime: &impl Runtime,
    worker: Uuid,
    once: bool,
) -> Result<(), Error> {
    // Declared first: the runs in `pending` borrow it.
    let assignments = AtomicUsize::new(0);
    let mut pending = FuturesUnordered::new();
    let mut poll = timer(1);
    let mut tolerance = crate::Tolerance::new(Duration::from_secs(120));
    let (claimed, mut claims) = mpsc::unbounded_channel();
    let mut failed = None;
    loop {
        let foreground_only = tokio::select! {
            _=poll.tick()=>false,
            _=crate::companion::foreground(),if !once=>true,
            Some(result)=pending.next(),if !pending.is_empty()=>{
                settled(result,once,&mut failed)?;
                continue
            }
        };
        // Runs stay polled during admission: a finishing run holds its owner's controls lock, which
        // the scheduler waits for, and it can release that lock only while it is being driven.
        let started = std::time::Instant::now();
        let admitted = {
            let own = pending
                .len()
                .saturating_sub(assignments.load(Ordering::Relaxed));
            let capacity = 8usize.saturating_sub(own);
            let admission = admit(pool, worker, capacity, foreground_only, &claimed);
            tokio::pin!(admission);
            loop {
                tokio::select! {
                    admitted=&mut admission=>break admitted,
                    Some(claim)=claims.recv()=>pending.push(counted(pool,runtime,claim,&assignments)),
                    Some(result)=pending.next(),if !pending.is_empty()=>settled(result,once,&mut failed)?,
                }
            }
        };
        while let Ok(claim) = claims.try_recv() {
            pending.push(counted(pool, runtime, claim, &assignments))
        }
        if once {
            while let Some(result) = pending.next().await {
                settled(result, once, &mut failed)?
            }
            admitted?;
            return failed.map_or(Ok(()), Err);
        }
        tolerance.check("Mira run admission", started, admitted)?;
    }
}
