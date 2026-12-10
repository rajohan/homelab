//! Private Unix listener shared with the Mira controller. Bootstrap and checks share one network slot.
mod access;
mod relay;
mod session;
mod transport;

use super::{Engine, Target, main_binding};
use access::{Grant, Key};
use axum::http::StatusCode;
use homelab_workspace::{
    broker::CWD,
    engine::{Duplex, guest::Guest},
    retained::Store,
};
use session::{Live, Settle};
use sqlx::PgPool;
use std::{sync::Arc, time::Duration};
use tokio::{
    sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch},
    time,
};
use uuid::Uuid;

const UNAVAILABLE: StatusCode = StatusCode::SERVICE_UNAVAILABLE;
const BUSY: StatusCode = StatusCode::CONFLICT;

#[derive(Clone)]
struct Context {
    pool: PgPool,
    target: Arc<Target>,
    hash: String,
    engine: Engine,
    store: Arc<Store>,
    slot: Arc<Semaphore>,
}
struct Channel {
    stream: Duplex,
    stop: watch::Receiver<bool>,
    /// For a tool call, what to check in the guest before the call's slot is free again.
    settle: Option<Settle>,
    _permit: OwnedSemaphorePermit,
}
enum Action {
    Prepare,
    Snapshot(String),
    Exec,
    /// One Mira workspace tool call.
    Tool,
    Close,
}
enum Reply {
    Json(StatusCode, Vec<u8>),
    Channel(Channel),
    Closed,
}
type ResultReply = Result<Reply, StatusCode>;
struct Request {
    key: Key,
    action: Action,
    reply: oneshot::Sender<ResultReply>,
}

struct HostState {
    ctx: Context,
    live: Option<Live>,
    last_close: Option<(Key, bool)>,
}
impl HostState {
    async fn close(&mut self) -> Result<(), StatusCode> {
        if let Some(live) = self.live.take() {
            let key = live.key;
            let result = live.close(&self.ctx).await;
            self.last_close = Some((key, result.is_ok()));
            result?;
        }
        Ok(())
    }
    async fn request(
        &mut self,
        request: &mut Request,
        stop: &mut watch::Receiver<bool>,
    ) -> ResultReply {
        let key = request.key;
        if matches!(&request.action, Action::Close) {
            // Finishing or blocking the task revokes permission to work. The same
            // lease can still close its own guest or collect its cleanup receipt.
            if self.live.as_ref().is_some_and(|live| live.key == key) {
                self.close().await?;
                return Ok(Reply::Closed);
            }
            if let Some((_, saved)) =
                self.last_close.filter(|(previous, _)| *previous == key)
            {
                return saved.then_some(Reply::Closed).ok_or(UNAVAILABLE);
            }
        }
        let grant = time::timeout(Duration::from_secs(10), access::grant(&self.ctx, key))
            .await
            .map_err(|_| UNAVAILABLE)??;
        if matches!(&request.action, Action::Close) {
            // A prepare that failed before opening a guest has nothing to release.
            return if self
                .live
                .as_ref()
                .is_some_and(|live| live.key.run == key.run)
            {
                Err(BUSY)
            } else {
                Ok(Reply::Closed)
            };
        }
        if matches!(&request.action, Action::Prepare)
            && self.live.is_none()
            && grant.host.is_none()
        {
            if sqlx::query_scalar::<_, Uuid>(crate::mira::executor::DRAIN)
                .fetch_optional(&self.ctx.pool)
                .await
                .map_err(|_| UNAVAILABLE)?
                .is_some()
            {
                return Err(BUSY);
            }
            // open_workspace disconnects and verifies the guest is offline before returning.
            // Keep the slot through bootstrap and any recovery, then let code checks use it.
            let _bootstrap = self.ctx.slot.try_acquire().map_err(|_| BUSY)?;
            let start = Live::start(&self.ctx, key, grant.clone());
            let result = tokio::select! {
                biased;
                _=stop.wait_for(|s|*s)=>Err(UNAVAILABLE),
                _=request.reply.closed()=>Err(BUSY),
                _=access::until_revoked(&self.ctx,key,&grant,None)=>Err(StatusCode::FORBIDDEN),
                result=time::timeout(Duration::from_secs(160),start)=>result.unwrap_or(Err(UNAVAILABLE)),
            };
            match result {
                Ok(session) => self.live = Some(session),
                Err(e) => {
                    self.ctx
                        .engine
                        .recover_workspace(self.ctx.target.host_id)
                        .await
                        .map_err(|_| UNAVAILABLE)?;
                    return Err(e);
                }
            }
        }
        let live = self
            .live
            .as_ref()
            .filter(|s| s.authorized(key, &grant) || s.admits(&grant))
            .ok_or(BUSY)?;
        // A delegated run edits in the workspace but cannot capture it for publication.
        if grant.host.is_some() && matches!(&request.action, Action::Snapshot(_)) {
            return Err(StatusCode::FORBIDDEN);
        }
        let mut revoked = live.cancelled();
        match &request.action {
            Action::Prepare => Ok(Reply::Json(
                StatusCode::OK,
                serde_json::to_vec(
                    &serde_json::json!({"cwd":CWD,"commit":live.revision}),
                )
                .map_err(|_| UNAVAILABLE)?,
            )),
            action => {
                let operate = async {
                    match action {
                        Action::Snapshot(base) => live.snapshot(&self.ctx, base).await,
                        Action::Exec | Action::Tool => {
                            if matches!(action, Action::Tool) {
                                live.tool().await
                            } else {
                                live.connect().await
                            }
                            .map(|mut channel| {
                                if grant.host.is_some() {
                                    channel.stop = access::guest_stop(
                                        &self.ctx,
                                        key,
                                        grant.clone(),
                                        channel.stop,
                                    );
                                }
                                Reply::Channel(channel)
                            })
                        }
                        _ => unreachable!(),
                    }
                };
                tokio::select! {
                    _=stop.wait_for(|s|*s)=>Err(UNAVAILABLE),
                    _=revoked.wait_for(|s|*s)=>Err(StatusCode::FORBIDDEN),
                    _=request.reply.closed()=>Err(BUSY),
                    result=time::timeout(Duration::from_secs(52),operate)=>result.unwrap_or(Err(UNAVAILABLE)),
                }
            }
        }
    }
    async fn run(
        mut self,
        mut incoming: mpsc::Receiver<Request>,
        mut stop: watch::Receiver<bool>,
    ) {
        let mut sweep = time::interval(Duration::from_secs(3600));
        loop {
            let revoked = self.live.as_ref().map(Live::cancelled);
            let ended = async {
                match revoked {
                    Some(mut receiver) => {
                        let _ = receiver.wait_for(|s| *s).await;
                    }
                    None => std::future::pending().await,
                }
            };
            tokio::select! {
                biased;
                _=async {let _=stop.wait_for(|s|*s).await;}=>break,
                _=ended=>{if self.close().await.is_err(){tracing::error!("Main workspace checkpoint or cleanup was interrupted")}},
                item=incoming.recv()=>{
                    let Some(mut request)=item else {break};
                    if !request.reply.is_closed(){
                        let result=self.request(&mut request,&mut stop).await;
                        if request.reply.send(result).is_err() && matches!(request.action,Action::Prepare) && self.live.as_ref().is_some_and(|s|s.key==request.key){
                            let _=self.close().await;
                        }
                    }
                },
                _=sweep.tick()=>{if self.live.is_none() && self.ctx.store.sweep().is_err(){tracing::warn!("Main workspace retention sweep failed")}},
            }
        }
        if self.close().await.is_err() {
            tracing::error!(
                "Main workspace did not confirm its final checkpoint or cleanup"
            )
        }
    }
}
pub(super) use transport::Broker;
