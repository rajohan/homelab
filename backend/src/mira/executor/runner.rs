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
use uuid::Uuid;

async fn execute(pool: &PgPool, runtime: &Runtime, claim: Claim) -> Result<(), Error> {
    let mut reply = Reply::default();
    let outcome = {
        let turn =
            crate::mira::github::with_cache(runtime.report(pool, &claim, &mut reply));
        tokio::pin!(turn);
        let deadline = async {
            if claim.budget == 0 {
                std::future::pending::<()>().await
            } else {
                tokio::time::sleep(Duration::from_secs(claim.budget)).await
            }
        };
        tokio::pin!(deadline);
        // The lease is renewed beside the turn, so a renewal that waits on the turn's own
        // transaction cannot stall it. A failed attempt is retried only while the lease is
        // still known to be valid, however long the attempt itself took.
        let lease = async {
            const EVERY: Duration = Duration::from_secs(8);
            let mut clock = crate::LeaseClock::new(Duration::from_secs(30));
            let mut renew = timer(EVERY.as_secs());
            loop {
                renew.tick().await;
                let sent = tokio::time::Instant::now();
                let renewed = async {
                    if !claim.renew(pool).await? {
                        return Ok(false);
                    }
                    RunPrincipal::check_lease(pool, claim.id, claim.token).await?;
                    Ok::<_, Error>(true)
                };
                match tokio::time::timeout(clock.remaining(), renewed).await {
                    Ok(Ok(true)) => clock.renewed(sent),
                    Ok(Err(error)) if error.transient() => eprintln!(
                        "Mira run {} lease renewal will retry: {}",
                        claim.id, error.1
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
    };
    let (text, parts) = reply.snapshot();
    claim
        .finish(pool, outcome, &text, &parts, &reply.published_text())
        .await
}

/// Reconcile leases, advance schedules and claim up to `capacity` runs. Claims made before a
/// failure are returned with it so that they still run.
async fn admit(
    pool: &PgPool,
    worker: Uuid,
    capacity: usize,
) -> (Vec<Claim>, Result<(), Error>) {
    let mut claims = Vec::new();
    let result = async {
        leases::reconcile(pool).await?;
        crate::mira::automations::tick(pool).await?;
        for lane in ["foreground", "general"] {
            while claims.len() < capacity {
                let Some(claim) = leases::claim(pool, worker, lane).await? else {
                    break;
                };
                claims.push(claim)
            }
        }
        Ok(())
    }
    .await;
    (claims, result)
}

/// A run that could not be settled is reconciled once its lease expires, so only a one-shot
/// executor treats that as fatal.
fn settled(result: Result<(), Error>, once: bool) -> Result<(), Error> {
    match result {
        Err(error) if !once => {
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
        let (claims, admitted) = {
            let admission = admit(pool, worker, 8usize.saturating_sub(pending.len()));
            tokio::pin!(admission);
            loop {
                tokio::select! {
                    admitted=&mut admission=>break admitted,
                    Some(result)=pending.next(),if !pending.is_empty()=>settled(result,once)?,
                }
            }
        };
        for claim in claims {
            pending.push(execute(pool, runtime, claim))
        }
        if once {
            admitted?;
            while let Some(result) = pending.next().await {
                result?
            }
            return Ok(());
        }
        tolerance.check("Mira run admission", admitted)?;
    }
}
