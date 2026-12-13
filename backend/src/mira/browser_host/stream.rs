use super::{
    lost,
    operator::{ClipboardRequest, Control},
    unavailable,
};
use crate::{Error, browser::live};
use homelab_workspace::engine::{ContainerKind, Engine, display::Mode, stdout};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::{
    io::{AsyncWriteExt, BufReader},
    net::UnixStream,
    sync::{Semaphore, mpsc, watch},
    time::{Duration, sleep, timeout},
};
use uuid::Uuid;

// Each passive connection owns one view-only stream process. Reserve capacity
// for control and workspace requests on the shared 16-connection listener.
const PASSIVE_VIEWERS: usize = 4;

/// Per-process endpoint, withdrawn with the host lease. A missing exit receipt retires the entire session.
pub(super) struct Endpoint {
    engine: Engine,
    process: Uuid,
    image: String,
    container: Option<String>,
    readers: Semaphore,
    pub control: Control,
    stop: watch::Sender<bool>,
}
impl Endpoint {
    pub(super) fn new(
        engine: Engine,
        process: Uuid,
        image: &str,
        container: Option<&str>,
    ) -> (Arc<Self>, mpsc::Receiver<ClipboardRequest>) {
        let (control, requests) = Control::new();
        (
            Arc::new(Self {
                control,
                engine,
                process,
                image: image.to_owned(),
                container: container.map(str::to_owned),
                readers: Semaphore::new(PASSIVE_VIEWERS),
                stop: watch::channel(false).0,
            }),
            requests,
        )
    }
    pub(super) fn retire(&self) {
        self.stop.send_replace(true);
    }
    pub(super) fn closed(&self) -> watch::Receiver<bool> {
        self.stop.subscribe()
    }
    pub(super) fn viewing(&self) -> bool {
        self.readers.available_permits() < PASSIVE_VIEWERS
            || self.control.current().is_some()
    }

    pub(super) async fn view(
        &self,
        socket: BufReader<UnixStream>,
        pool: &PgPool,
        owner: &str,
        q: &live::QueryParams,
        route: &live::Route,
    ) -> Result<(), Error> {
        let container = self.container.as_deref().ok_or_else(lost)?;
        let mut closed = self.closed();
        if route.process != self.process || *closed.borrow() {
            return Err(lost());
        }
        // One connection carries input at a time, with or without a handover.
        let (view, operator, mode) = if route.control || (route.input && q.input()) {
            let viewer = self
                .control
                .connect(q.epoch.ok_or_else(lost)?, q.recipient(), q.claim_input())
                .await?;
            (
                None,
                Some(viewer),
                if q.input() {
                    Mode::Input
                } else {
                    Mode::Control
                },
            )
        } else {
            let permit = self.readers.try_acquire().map_err(|_| {
                Error::conflict("All browser viewing connections are in use.")
            })?;
            (Some(permit), None, Mode::View)
        };
        let _view_slot = view;
        let guest =
            self.engine
                .container(ContainerKind::Browser, self.process, &self.image);
        let display = guest.display(container, mode).await.map_err(unavailable)?;
        let wire = match display.start().await {
            Ok(wire) => wire,
            Err(error) => {
                self.retire();
                return Err(unavailable(error));
            }
        };
        let (mut output, mut input) = tokio::io::split(wire);
        let (mut client, mut screen) = tokio::io::split(socket);
        let authorized = || async {
            let current = timeout(Duration::from_secs(2), live::route(pool, owner, q))
                .await
                .map_err(|_| lost())??;
            if current != *route {
                return Err(lost());
            }
            Ok(())
        };
        let relay = async {
            // A handover waits for the file controls to be armed. Beside Mira's work
            // they are armed while the connection is already in use.
            match &operator {
                Some(operator) if route.control => operator.ready().await?,
                Some(operator) => operator.arm(),
                None => (),
            }
            authorized().await?;
            let renew = async {
                loop {
                    sleep(Duration::from_millis(750)).await;
                    authorized().await?;
                }
            };
            tokio::select! {
                biased;
                _ = closed.wait_for(|closing| *closing) => Err(lost()),
                _ = async { if let Some(ref operator) = operator { operator.displaced().await; } else { std::future::pending::<()>().await; } } => Ok(()),
                result = renew => result,
                result = tokio::io::copy(&mut client, &mut input) => result.map(|_| ()).map_err(unavailable),
                result = stdout::copy(&mut output, &mut screen, stdout::Limit::Frame(4 << 20)) => result.map_err(unavailable),
            }
        }
        .await;
        // Docker requires stdin EOF even when the viewer left with a blocked picture.
        if let Some(ref operator) = operator {
            operator.disconnect();
        }
        drop(screen);
        drop(client);
        let cleanup = async {
            input.shutdown().await?;
            let drain = async {
                let _ = tokio::io::copy(&mut output, &mut tokio::io::sink()).await;
            };
            tokio::pin!(drain);
            let stopped = display.stopped();
            tokio::pin!(stopped);
            tokio::select! { r=&mut stopped=>r, _=&mut drain=>stopped.await }
        };
        if !matches!(timeout(Duration::from_secs(12), cleanup).await, Ok(Ok(()))) {
            self.retire();
            return Err(lost());
        }
        relay
    }
}
