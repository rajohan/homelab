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
        let mut renew = timer(8);
        let deadline = async {
            if claim.budget == 0 {
                std::future::pending::<()>().await
            } else {
                tokio::time::sleep(Duration::from_secs(claim.budget)).await
            }
        };
        tokio::pin!(deadline);
        loop {
            tokio::select! {
                result=&mut turn=>break result.unwrap_or(Outcome::Unknown),
                _=&mut deadline=>break Outcome::TimedOut,
                _=renew.tick()=>{
                    if !claim.renew(pool).await?||RunPrincipal::check_lease(pool,claim.id,claim.token).await.is_err(){
                        break Outcome::Stopped
                    }
                }
            }
        }
    };
    let (text, parts) = reply.snapshot();
    claim
        .finish(pool, outcome, &text, &parts, &reply.published_text())
        .await
}

pub(super) async fn run(
    pool: &PgPool,
    runtime: &Runtime,
    worker: Uuid,
    once: bool,
) -> Result<(), Error> {
    let mut pending = FuturesUnordered::new();
    let mut poll = timer(1);
    loop {
        tokio::select! {
            _=poll.tick()=>{
                leases::reconcile(pool).await?;
                crate::mira::automations::tick(pool).await?;
                for lane in ["foreground","general"]{
                    while pending.len()<8{
                        let Some(claim)=leases::claim(pool,worker,lane).await? else{break};
                        pending.push(execute(pool,runtime,claim))
                    }
                }
                if once{
                    while let Some(result)=pending.next().await{result?}
                    return Ok(())
                }
            }
            Some(result)=pending.next(),if !pending.is_empty()=>result?,
        }
    }
}
