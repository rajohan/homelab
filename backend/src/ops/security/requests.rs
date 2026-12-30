//! Read one hour without keeping a second access log. The worker owns the
//! pinned SSH connection. Only Dashboard and that worker share the socket.
use crate::Error;
use chrono::Utc;
use homelab_versions::edge_requests::Query;
use serde_json::Value;

#[cfg(unix)]
pub(in crate::ops) use local::{listen, support};

fn unavailable() -> Error {
    Error::precondition(
        "Edge request history is unavailable. Check the worker and the Edge host tool.",
    )
}

pub(in crate::ops) async fn read(input: Value) -> Result<Value, Error> {
    let query: Query = serde_json::from_value(input)
        .map_err(|_| Error::bad("Invalid request history filter."))?;
    if !query.valid(Utc::now()) {
        return Err(Error::bad(
            "Choose one of the last 24 hours and a valid filter.",
        ));
    }
    #[cfg(unix)]
    {
        let page = local::fetch(&query).await?;
        Ok(serde_json::to_value(page)?)
    }
    #[cfg(not(unix))]
    Err(unavailable())
}

#[cfg(unix)]
mod local {
    use super::{Error, Query, Utc, unavailable};
    use crate::ops::{
        host,
        security::{country, edge},
    };
    use homelab_versions::edge_requests::{INPUT_BYTES, OUTPUT_BYTES, Page};
    use serde::{Serialize, de::DeserializeOwned};
    use std::{
        io,
        path::{Path, PathBuf},
        sync::atomic::{AtomicBool, Ordering},
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::UnixStream,
        task::JoinSet,
        time::{sleep, timeout},
    };

    // Older Edge binaries ignore stdin and count every status read as a
    // heartbeat. Wait for a regular collection to advertise this protocol.
    static SUPPORTED: AtomicBool = AtomicBool::new(false);

    pub(in crate::ops) fn support(available: bool) {
        SUPPORTED.store(available, Ordering::Relaxed);
    }

    fn socket() -> Option<PathBuf> {
        std::env::var_os("HOMELAB_EDGE_REQUESTS_SOCKET")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute() && path.file_name().is_some())
    }

    async fn receive<T: DeserializeOwned>(
        stream: &mut UnixStream,
        limit: u64,
    ) -> Result<T, Error> {
        let mut bytes = Vec::new();
        stream
            .take(limit + 1)
            .read_to_end(&mut bytes)
            .await
            .map_err(|_| unavailable())?;
        if bytes.len() as u64 > limit {
            return Err(unavailable());
        }
        serde_json::from_slice(&bytes).map_err(|_| unavailable())
    }

    async fn send(
        stream: &mut UnixStream,
        value: &impl Serialize,
        limit: u64,
    ) -> Result<(), Error> {
        let bytes = serde_json::to_vec(value)?;
        if bytes.len() as u64 > limit {
            return Err(unavailable());
        }
        stream.write_all(&bytes).await.map_err(|_| unavailable())?;
        stream.shutdown().await.map_err(|_| unavailable())
    }

    pub(super) async fn fetch(query: &Query) -> Result<Page, Error> {
        timeout(Duration::from_secs(12), async {
            let mut stream = UnixStream::connect(socket().ok_or_else(unavailable)?)
                .await
                .map_err(|_| unavailable())?;
            send(&mut stream, query, INPUT_BYTES).await?;
            receive(&mut stream, OUTPUT_BYTES).await
        })
        .await
        .map_err(|_| unavailable())?
    }

    async fn respond(mut stream: UnixStream) -> Result<(), Error> {
        let query: Query = receive(&mut stream, INPUT_BYTES).await?;
        if !query.valid(Utc::now()) || !SUPPORTED.load(Ordering::Relaxed) {
            return Err(unavailable());
        }
        let target = edge()?.ok_or_else(unavailable)?;
        let reply = host::call(
            &target,
            "edge-security-status",
            &serde_json::to_value(&query)?,
            Duration::from_secs(8),
        )
        .await?;
        let mut page: Page = serde_json::from_value(reply).map_err(|_| unavailable())?;
        if !page.matches(&query) {
            return Err(unavailable());
        }
        let countries = country::current(false);
        for row in &mut page.entries {
            row.country = match (row.local, row.client) {
                (false, Some(ip)) => {
                    countries.as_ref().and_then(|db| db.lookup(&ip.to_string()))
                }
                _ => None,
            };
        }
        send(&mut stream, &page, OUTPUT_BYTES).await
    }

    async fn serve(path: &Path) -> io::Result<()> {
        let (listener, _socket) = crate::mira::socket::listen(path).await?;
        let mut jobs = JoinSet::new();
        loop {
            tokio::select! {
                _ = jobs.join_next(), if !jobs.is_empty() => (),
                accepted = listener.accept(), if jobs.len() < 2 => {
                    let (stream, _) = accepted?;
                    jobs.spawn(async move {
                        let _ = timeout(Duration::from_secs(10), respond(stream)).await;
                    });
                }
            }
        }
    }

    // A missing or busy socket must not interrupt the scheduler, the safety
    // heartbeat or any other job. Dropping this set closes the listener.
    pub(in crate::ops) fn listen(once: bool) -> JoinSet<()> {
        let mut jobs = JoinSet::new();
        if !once && let Some(path) = socket() {
            jobs.spawn(async move {
                while let Err(error) = serve(&path).await {
                    tracing::warn!(kind = ?error.kind(), "Edge request history listener will retry");
                    sleep(Duration::from_secs(30)).await;
                }
            });
        }
        jobs
    }
}
