//! One workspace: the task that opens it for an operator run, serves that run and the
//! agents it delegates to, one request at a time, and closes it.
use super::*;

/// How long a workspace waits for the network slot that a code check or another
/// workspace's preparation holds.
const NETWORK_WAIT: Duration = Duration::from_secs(120);

/// Open a workspace for `request`'s run and serve it until it closes. Returns whether it
/// saved and closed cleanly, or `None` when it never opened.
pub(super) async fn serve(
    ctx: Context,
    grant: Grant,
    request: Request,
    mut incoming: mpsc::Receiver<Forwarded>,
    stop: watch::Receiver<bool>,
) -> Option<bool> {
    let key = request.key;
    let saved = work(ctx, grant, request, &mut incoming, stop).await;
    // What was still waiting gets the workspace's outcome; the broker answers anything later.
    incoming.close();
    while let Ok((request, _)) = incoming.try_recv() {
        let result = match request.action {
            Action::Close if request.key == key && saved != Some(false) => {
                Ok(Reply::Closed)
            }
            Action::Close if request.key == key => Err(UNAVAILABLE.into()),
            _ => Err(BUSY.into()),
        };
        let _ = request.reply.send(result);
    }
    saved
}

async fn work(
    ctx: Context,
    grant: Grant,
    mut request: Request,
    incoming: &mut mpsc::Receiver<Forwarded>,
    mut stop: watch::Receiver<bool>,
) -> Option<bool> {
    let key = request.key;
    let workspace = match open(&ctx, &grant, &mut request, &mut stop).await {
        Ok(live) => Workspace { ctx, live },
        Err(refusal) => {
            refuse(request, refusal);
            return None;
        }
    };
    if request.reply.send(workspace.prepared()).is_err() {
        // The run gave up waiting, so nothing would use or close the workspace.
        return Some(workspace.close().await);
    }
    loop {
        let mut revoked = workspace.live.cancelled();
        tokio::select! {
            biased;
            _=async {let _=stop.wait_for(|s|*s).await;}=>break,
            _=async {let _=revoked.wait_for(|s|*s).await;}=>{
                let saved=workspace.close().await;
                if !saved {tracing::error!("Main workspace checkpoint or cleanup was interrupted")}
                return Some(saved);
            },
            item=incoming.recv()=>{
                let Some((mut request,grant))=item else {break};
                if request.reply.is_closed(){continue}
                // Only the run that opened the workspace closes it.
                let Some(grant)=grant else {
                    let saved=workspace.close().await;
                    let result=saved.then_some(Reply::Closed).ok_or(UNAVAILABLE);
                    let _=request.reply.send(result.map_err(Refusal::from));
                    return Some(saved);
                };
                let result=workspace.request(&mut request,&grant,&mut stop).await;
                if request.reply.send(result).is_err() && matches!(request.action,Action::Prepare) && request.key==key{
                    return Some(workspace.close().await);
                }
            },
        }
    }
    let saved = workspace.close().await;
    if !saved {
        tracing::error!("Main workspace did not confirm its final checkpoint or cleanup");
    }
    Some(saved)
}

/// Start the guest. Bootstrap is the one step with network access, so it waits its turn for
/// the slot code checks use too, and keeps it through any recovery.
async fn open(
    ctx: &Context,
    grant: &Grant,
    request: &mut Request,
    stop: &mut watch::Receiver<bool>,
) -> Result<Live, Refusal> {
    let key = request.key;
    let mut network = None;
    let start = async {
        match time::timeout(NETWORK_WAIT, ctx.slot.clone().acquire_owned()).await {
            Ok(Ok(permit)) => network = Some(permit),
            Ok(Err(_)) => return Err(Refusal::from(UNAVAILABLE)),
            Err(_) => return Err(busy(Reason::Network, vec![])),
        }
        let start = Live::start(ctx, grant.clone());
        time::timeout(Duration::from_secs(160), start)
            .await
            .unwrap_or_else(|_| {
                tracing::warn!("Main workspace did not open within 160 seconds");
                Err(UNAVAILABLE)
            })
            .map_err(Refusal::from)
    };
    let result = tokio::select! {
        biased;
        _=stop.wait_for(|s|*s)=>Err(UNAVAILABLE.into()),
        _=request.reply.closed()=>Err(BUSY.into()),
        _=access::until_revoked(ctx,key,grant,None)=>Err(StatusCode::FORBIDDEN.into()),
        result=start=>result,
    };
    if result.is_err() && network.is_some() {
        ctx.engine
            .recover_workspace(ctx.target.host_id, key.run)
            .await
            .map_err(|_| UNAVAILABLE)?;
    }
    result
}

struct Workspace {
    ctx: Context,
    live: Live,
}
impl Workspace {
    fn prepared(&self) -> ResultReply {
        let checkout = serde_json::json!({"cwd":CWD,"commit":self.live.revision});
        let body = serde_json::to_vec(&checkout).map_err(|_| UNAVAILABLE)?;
        Ok(Reply::Json(StatusCode::OK, body))
    }
    async fn request(
        &self,
        request: &mut Request,
        grant: &Grant,
        stop: &mut watch::Receiver<bool>,
    ) -> ResultReply {
        let (live, key, action) = (&self.live, request.key, &request.action);
        // The request may have waited behind other work here, so the grant the broker
        // routed it by is read again. A run whose access changed meanwhile, such as an
        // agent no longer allowed to edit code, gets nothing done.
        let current =
            time::timeout(Duration::from_secs(10), access::grant(&self.ctx, key))
                .await
                .map_err(|_| UNAVAILABLE)??;
        if &current != grant {
            return Err(StatusCode::FORBIDDEN.into());
        }
        if !live.admits(grant) {
            return Err(BUSY.into());
        }
        let mut slot = None;
        let operate = async {
            let result = match action {
                Action::Network(call) => {
                    if grant.workspace != key {
                        return Err(StatusCode::FORBIDDEN.into());
                    }
                    let permit = self
                        .ctx
                        .slot
                        .clone()
                        .try_acquire_owned()
                        .map_err(|_| busy(Reason::Network, vec![]))?;
                    access::consume(&self.ctx, key, call).await?;
                    slot = Some(permit);
                    let target = &self.ctx.target;
                    self.ctx
                        .engine
                        .public_command(
                            target.host_id,
                            call.receipt,
                            &target.image_id,
                            &target.egress,
                            &call.command,
                        )
                        .await
                        .map(|reply| Reply::Json(StatusCode::OK, reply))
                        .map_err(|_| UNAVAILABLE)
                }
                Action::Prepare => return self.prepared(),
                // A delegated run edits in the workspace but cannot capture it for publication.
                Action::Snapshot(_) if grant.workspace != key => {
                    Err(StatusCode::FORBIDDEN)
                }
                Action::Snapshot(base) => live.snapshot(&self.ctx, base).await,
                Action::Tool => live.tool().await.map(|mut channel| {
                    if grant.workspace != key {
                        channel.stop = access::guest_stop(
                            &self.ctx,
                            key,
                            grant.clone(),
                            channel.stop,
                        );
                    }
                    Reply::Channel(channel)
                }),
                Action::Close => Err(BUSY),
            };
            result.map_err(Refusal::from)
        };
        let mut revoked = live.cancelled();
        let budget = if matches!(action, Action::Network(_)) {
            125
        } else {
            52
        };
        let result = tokio::select! {
            _=stop.wait_for(|s|*s)=>Err(UNAVAILABLE.into()),
            _=revoked.wait_for(|s|*s)=>Err(StatusCode::FORBIDDEN.into()),
            _=request.reply.closed()=>Err(BUSY.into()),
            result=time::timeout(Duration::from_secs(budget),operate)=>result.unwrap_or(Err(UNAVAILABLE.into())),
        };
        // Hold the exclusive network slot through cleanup even on cancellation.
        if let Action::Network(call) = action
            && slot.is_some()
            && result.is_err()
        {
            self.ctx
                .engine
                .recover_workspace(self.ctx.target.host_id, call.receipt)
                .await
                .map_err(|_| UNAVAILABLE)?;
        }
        result
    }
    /// Save the conversation's edits and remove the guest. Returns whether both happened;
    /// a guest that could not be closed is removed without saving.
    async fn close(self) -> bool {
        let (engine, host, run) = (
            self.ctx.engine.clone(),
            self.ctx.target.host_id,
            self.live.owner().run,
        );
        let saved = self.live.close().await.is_ok();
        if !saved && engine.recover_workspace(host, run).await.is_err() {
            tracing::warn!("A Main workspace container could not be removed yet");
        }
        saved
    }
}
