use super::*;
use homelab_workspace::{Plan, broker::SnapshotProblem, retained};
use tokio::task::JoinSet;

pub(super) struct Live {
    pub key: Key,
    grant: Grant,
    pub revision: String,
    storage_key: String,
    guest: Arc<Guest>,
    peers: Arc<Semaphore>,
    stop: watch::Sender<bool>,
    monitor: JoinSet<()>,
}
impl Live {
    pub async fn start(
        ctx: &Context,
        key: Key,
        permission: Grant,
    ) -> Result<Self, StatusCode> {
        let chat_key =
            retained::key(&ctx.target.owner, &permission.conversation.to_string());
        let checkpoint = if permission.preparation.is_some() {
            None
        } else {
            ctx.store.load(&chat_key).map_err(|_| UNAVAILABLE)?
        };
        let revision = checkpoint
            .as_ref()
            .map_or("refs/heads/main", |c| c.revision.as_str());
        ctx.engine
            .recover_workspace(ctx.target.host_id)
            .await
            .map_err(|_| UNAVAILABLE)?;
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
            .map_err(|_| UNAVAILABLE)?;
        let guest = Arc::new(guest);
        let (storage_key, checkpoint) = match permission.preparation {
            Some(preparation) => ctx
                .store
                .load_preparation(&chat_key, preparation.task, &base)
                .map_err(|_| UNAVAILABLE)?,
            None => (chat_key, checkpoint),
        };
        if let Some(checkpoint) = checkpoint {
            let mut reader = tokio::fs::File::from_std(checkpoint.archive);
            guest.restore(&mut reader).await.map_err(|_| UNAVAILABLE)?;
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
            monitor,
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
    pub async fn connect(&self) -> Result<Channel, StatusCode> {
        self.channel(self.guest.connect()).await
    }
    /// A stream to one Mira workspace tool call in the guest.
    pub async fn tool(&self) -> Result<Channel, StatusCode> {
        self.channel(self.guest.tool()).await
    }
    async fn channel(
        &self,
        stream: impl Future<Output = std::io::Result<Duplex>>,
    ) -> Result<Channel, StatusCode> {
        let permit = self
            .peers
            .clone()
            .try_acquire_owned()
            .map_err(|_| StatusCode::TOO_MANY_REQUESTS)?;
        let stream = stream.await.map_err(|_| UNAVAILABLE)?;
        Ok(Channel {
            stream,
            stop: self.cancelled(),
            _permit: permit,
        })
    }
    pub async fn snapshot(
        &self,
        ctx: &Context,
        revision: &str,
    ) -> Result<Reply, StatusCode> {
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
        let save = async {
            let _all = self.peers.acquire_many(6).await.map_err(|_| UNAVAILABLE)?;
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
