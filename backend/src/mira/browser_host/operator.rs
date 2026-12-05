//! One input connection per browser. A handover waits for the previous RFB process to exit.
use super::{channel::Channel, lease::Lease, lost, unavailable};
use crate::{Error, browser::Clipboard};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use tokio::sync::{Semaphore, SemaphorePermit, mpsc, oneshot, watch};
use tokio::time::{Duration, timeout};
use uuid::Uuid;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Viewer {
    pub id: Uuid,
    pub epoch: Uuid,
    pub recipient: Option<Uuid>,
}
pub(super) struct Control {
    gate: Semaphore,
    viewer: watch::Sender<Option<Viewer>>,
    armed: watch::Sender<Option<Uuid>>,
    clipboard: mpsc::Sender<ClipboardRequest>,
}
pub(super) struct Registration<'a> {
    control: &'a Control,
    viewer: Viewer,
    _permit: SemaphorePermit<'a>,
}

impl Control {
    pub fn new() -> (Self, mpsc::Receiver<ClipboardRequest>) {
        let (clipboard, receiver) = mpsc::channel(1);
        (
            Self {
                gate: Semaphore::new(1),
                viewer: watch::channel(None).0,
                armed: watch::channel(None).0,
                clipboard,
            },
            receiver,
        )
    }
    pub async fn connect(
        &self,
        epoch: Uuid,
        recipient: Option<Uuid>,
        claim: bool,
    ) -> Result<Registration<'_>, Error> {
        let busy = || Error::conflict("The browser input connection is busy.");
        let permit = if claim {
            // A deliberate gesture can move input between two views of the same
            // human generation. The old process keeps its permit until it exits.
            self.viewer.send_if_modified(|v| {
                if v.is_some_and(|v| v.epoch == epoch) {
                    *v = None;
                    true
                } else {
                    false
                }
            });
            timeout(Duration::from_secs(14), self.gate.acquire())
                .await
                .map_err(|_| busy())?
                .map_err(|_| lost())?
        } else {
            self.gate.try_acquire().map_err(|_| busy())?
        };
        let viewer = Viewer {
            id: Uuid::new_v4(),
            epoch,
            recipient,
        };
        self.viewer.send_replace(Some(viewer));
        Ok(Registration {
            control: self,
            viewer,
            _permit: permit,
        })
    }
    /// The durable claim already prevents a new transfer to a human; wait for the old input process to close.
    pub async fn model(&self) -> Result<SemaphorePermit<'_>, Error> {
        timeout(Duration::from_secs(14), self.gate.acquire())
            .await
            .map_err(|_| lost())?
            .map_err(|_| lost())
    }
    pub fn current(&self) -> Option<Viewer> {
        *self.viewer.borrow()
    }
    pub fn ack(&self, id: Uuid) {
        self.armed.send_replace(Some(id));
    }
    pub async fn clipboard(
        &self,
        epoch: Uuid,
        command: Clipboard,
    ) -> Result<Value, Error> {
        if !command.valid() {
            return Err(Error::bad("Clipboard text is too long."));
        }
        let viewer = self
            .current()
            .filter(|v| v.epoch == epoch && *self.armed.borrow() == Some(v.id))
            .ok_or_else(lost)?;
        let (reply, result) = oneshot::channel();
        self.clipboard
            .try_send(ClipboardRequest {
                viewer,
                command,
                reply,
            })
            .map_err(|_| lost())?;
        timeout(Duration::from_secs(12), result)
            .await
            .map_err(|_| lost())?
            .map_err(|_| lost())?
    }
}
impl Registration<'_> {
    pub async fn displaced(&self) {
        let mut viewer = self.control.viewer.subscribe();
        let _ = viewer.wait_for(|v| *v != Some(self.viewer)).await;
    }
    pub async fn ready(&self) -> Result<(), Error> {
        let mut ready = self.control.armed.subscribe();
        tokio::select! {
            biased;
            _ = self.displaced() => Err(lost()),
            result = timeout(Duration::from_secs(10), ready.wait_for(|v| *v == Some(self.viewer.id))) =>
                result.map_err(|_| lost())?.map(|_| ()).map_err(|_| lost()),
        }
    }
    pub fn disconnect(&self) {
        self.control.viewer.send_replace(None);
    }
}
impl Drop for Registration<'_> {
    fn drop(&mut self) {
        self.disconnect();
    }
}

pub(super) struct ClipboardRequest {
    viewer: Viewer,
    command: Clipboard,
    reply: oneshot::Sender<Result<Value, Error>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClipboardResult {
    ok: bool,
    text: Option<String>,
}
impl ClipboardRequest {
    pub async fn run(
        self,
        pool: &PgPool,
        lease: &Lease,
        channel: &mut Channel,
        control: &Control,
    ) -> Result<(), Error> {
        if self.reply.is_closed() || control.current() != Some(self.viewer) {
            return Ok(());
        }
        let fence =
            match crate::browser::console::try_input_fence(pool, lease.access).await {
                Ok(fence) => fence,
                Err(error) => {
                    let _ = self.reply.send(Err(error));
                    return Ok(());
                }
            };
        let authorized = || async {
            let mut tx = pool.begin().await?;
            let row = lease.authority(&mut tx).await?;
            let permitted = row.try_get::<String, _>("controller")? == "human"
                && row.try_get::<Option<Uuid>, _>("epoch")? == Some(self.viewer.epoch)
                && lease.mode == "control";
            tx.commit().await?;
            Ok::<bool, Error>(permitted && control.current() == Some(self.viewer))
        };
        if !authorized().await? || self.reply.is_closed() {
            return Ok(());
        }
        let value = channel
            .request("clipboard", json!(self.command))
            .await
            .map_err(unavailable)?;
        let result: ClipboardResult = serde_json::from_value(value)?;
        let output = match (result.ok, result.text) {
            (false, None) => json!({"ok":false}),
            (true, Some(text)) if text.encode_utf16().count() <= 8192 => {
                json!({"ok":true,"text":text})
            }
            _ => return Err(lost()),
        };
        if authorized().await? {
            fence.commit().await?;
            let _ = self.reply.send(Ok(output));
        }
        Ok(())
    }
}
