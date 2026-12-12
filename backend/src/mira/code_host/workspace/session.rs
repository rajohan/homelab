use super::*;
use homelab_workspace::{Plan, broker::SnapshotProblem, retained};
use std::sync::atomic::{AtomicBool, Ordering};
use tokio::{
    sync::{OwnedRwLockReadGuard, RwLock},
    task::JoinSet,
};

pub(super) struct Live {
    pub key: Key,
    grant: Grant,
    pub revision: String,
    storage_key: String,
    guest: Arc<Guest>,
    peers: Arc<Semaphore>,
    stop: watch::Sender<bool>,
    /// Something a tool call started may still run in the guest, so the workspace
    /// closes without saving.
    tainted: Arc<AtomicBool>,
    /// Held by each tool call until it has settled, and taken whole by a snapshot, so a
    /// snapshot never reads the checkout while a call, or what it left, can change it.
    calls: Arc<RwLock<()>>,
    monitor: JoinSet<()>,
    /// Room in the store for the archive this workspace saves when it closes, so another
    /// workspace saving first cannot leave it without a place.
    _room: retained::Reservation,
}

/// What a tool call leaves to check in the guest once it ends. Its helper ends everything
/// the command started before it exits, but the command runs as the same user and can kill
/// it first. Then every process the guest does not need is ended before the call's slot is
/// free again, and when even that fails, the workspace closes without saving.
pub(super) struct Settle {
    guest: Arc<Guest>,
    exec: String,
    tainted: Arc<AtomicBool>,
    stop: watch::Sender<bool>,
    _call: OwnedRwLockReadGuard<()>,
}
impl Settle {
    pub async fn run(self) {
        if self.guest.succeeded(&self.exec, 15).await.unwrap_or(false)
            || self.guest.reap().await.is_ok()
        {
            return;
        }
        self.tainted.store(true, Ordering::SeqCst);
        self.stop.send_replace(true);
    }
}
/// Every step that fails reads as unavailable to the run, so the log names the step.
fn failed(step: &'static str) -> impl FnOnce(std::io::Error) -> StatusCode {
    move |error| {
        tracing::warn!("Main workspace could not {step}: {error}");
        UNAVAILABLE
    }
}
impl Live {
    pub async fn start(
        ctx: &Context,
        key: Key,
        permission: Grant,
    ) -> Result<Self, StatusCode> {
        let chat_key =
            retained::key(&ctx.target.owner, &permission.conversation.to_string());
        let storage_key = match permission.preparation {
            Some(preparation) => retained::task_key(&chat_key, preparation.task),
            None => chat_key.clone(),
        };
        // Room is taken before the bootstrap, so a store that has none costs no bootstrap.
        let room = ctx
            .store
            .reserve(&storage_key)
            .map_err(failed("keep room for its saved edits"))?;
        let checkpoint = match permission.preparation {
            Some(_) => None,
            None => ctx
                .store
                .load(&chat_key)
                .map_err(failed("read the conversation's saved edits"))?,
        };
        let revision = checkpoint
            .as_ref()
            .map_or("refs/heads/main", |c| c.revision.as_str());
        ctx.engine
            .recover_workspace(ctx.target.host_id, key.run)
            .await
            .map_err(failed("remove the run's earlier container"))?;
        let (guest, base) = ctx
            .engine
            .open_workspace(
                ctx.target.host_id,
                key.run,
                &ctx.target.image_id,
                &ctx.target.egress,
                revision,
            )
            .await
            .map_err(failed("start and bootstrap its container"))?;
        let guest = Arc::new(guest);
        let checkpoint = match permission.preparation {
            Some(preparation) => ctx
                .store
                .load_preparation(&chat_key, preparation.task, &base)
                .map_err(failed("read the task's saved edits"))?,
            None => checkpoint,
        };
        if let Some(checkpoint) = checkpoint {
            let mut reader = tokio::fs::File::from_std(checkpoint.archive);
            guest
                .restore(&mut reader)
                .await
                .map_err(failed("restore its saved edits"))?;
        }
        if access::grant(ctx, key).await? != permission {
            return Err(StatusCode::FORBIDDEN);
        }
        let (stop, _) = watch::channel(false);
        let mut monitor = JoinSet::new();
        let (context, copy, expected, cancel) =
            (ctx.clone(), guest.clone(), permission.clone(), stop.clone());
        monitor.spawn(async move {
            access::until_revoked(&context, key, &expected, Some(&copy)).await;
            cancel.send_replace(true);
        });
        Ok(Self {
            key,
            grant: permission,
            revision: base,
            storage_key,
            guest,
            peers: Arc::new(Semaphore::new(6)),
            stop,
            tainted: Arc::new(AtomicBool::new(false)),
            calls: Arc::new(RwLock::new(())),
            monitor,
            _room: room,
        })
    }
    pub fn cancelled(&self) -> watch::Receiver<bool> {
        self.stop.subscribe()
    }
    pub fn authorized(&self, key: Key, grant: &Grant) -> bool {
        self.key == key && &self.grant == grant && !*self.stop.borrow()
    }
    /// Whether a delegated run's grant names this workspace: the run that opened it
    /// delegated to it, on the same conversation.
    pub fn admits(&self, grant: &Grant) -> bool {
        grant.host == Some(self.key.run)
            && grant.conversation == self.grant.conversation
            && !*self.stop.borrow()
    }
    /// A stream to one Mira checkout tool call in the guest.
    pub async fn tool(&self) -> Result<Channel, StatusCode> {
        let permit = self
            .peers
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        let call = self
            .calls
            .clone()
            .try_read_owned()
            .map_err(|_| StatusCode::CONFLICT)?;
        let (exec, stream) = self.guest.tool().await.map_err(|_| UNAVAILABLE)?;
        Ok(Channel {
            stream,
            stop: self.cancelled(),
            settle: Settle {
                guest: self.guest.clone(),
                exec,
                tainted: self.tainted.clone(),
                stop: self.stop.clone(),
                _call: call,
            },
            _permit: permit,
        })
    }
    pub async fn snapshot(
        &self,
        ctx: &Context,
        revision: &str,
    ) -> Result<Reply, StatusCode> {
        // A call still running or settling, such as one of an agent whose access ended,
        // could change the checkout while it is read, so the snapshot waits for none.
        let _calls = self.calls.try_write().map_err(|_| StatusCode::CONFLICT)?;
        if self.tainted.load(Ordering::SeqCst) {
            return Err(UNAVAILABLE);
        }
        let document = self
            .guest
            .snapshot(revision)
            .await
            .map_err(|_| UNAVAILABLE)?;
        if !self.authorized(self.key, &access::grant(ctx, self.key).await?) {
            return Err(StatusCode::FORBIDDEN);
        }
        if let Some(problem) = SnapshotProblem::parse(&document) {
            return Ok(Reply::Json(
                StatusCode::UNPROCESSABLE_ENTITY,
                serde_json::to_vec(&problem).map_err(|_| UNAVAILABLE)?,
            ));
        }
        Plan::parse(document.strip_suffix(b"\n").unwrap_or(&document), revision)
            .map_err(|_| UNAVAILABLE)?;
        Ok(Reply::Json(StatusCode::OK, document))
    }
    pub async fn close(mut self, ctx: &Context) -> Result<(), StatusCode> {
        self.stop.send_replace(true);
        self.monitor.shutdown().await;
        if self.tainted.load(Ordering::SeqCst) {
            // What a call started may still run, so nothing it could have changed is
            // saved. The guest ends once its last holder lets it go.
            if let Ok(guest) = Arc::try_unwrap(self.guest) {
                guest.close().await.map_err(|_| UNAVAILABLE)?;
            }
            return Err(UNAVAILABLE);
        }
        let save = async {
            let _all = self.peers.acquire_many(6).await.map_err(|_| UNAVAILABLE)?;
            // Nothing a command left behind may change the checkout while it is saved.
            self.guest.reap().await.map_err(|_| UNAVAILABLE)?;
            let staged = ctx
                .store
                .stage(&self.storage_key, &self.revision)
                .map_err(|_| UNAVAILABLE)?;
            let mut file = staged.async_writer().map_err(|_| UNAVAILABLE)?;
            self.guest.save(&mut file).await.map_err(|_| UNAVAILABLE)?;
            drop(file);
            staged.commit().map_err(|_| UNAVAILABLE)
        };
        let result = time::timeout(Duration::from_secs(20), save)
            .await
            .map_err(|_| UNAVAILABLE);
        let guest = Arc::try_unwrap(self.guest).map_err(|_| UNAVAILABLE)?;
        guest.close().await.map_err(|_| UNAVAILABLE)?;
        result?
    }
}
