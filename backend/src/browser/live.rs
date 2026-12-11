use super::*;
use serde::Serialize;
use std::{
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::io::{
    AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};

pub(super) trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}
pub(super) type Stream = Box<dyn Socket>;
fn unreachable() -> Error {
    Error(
        axum::http::StatusCode::SERVICE_UNAVAILABLE,
        "The browser display is unavailable.".into(),
    )
}
pub(crate) fn root() -> Result<PathBuf, Error> {
    std::env::var_os("HOMELAB_MIRA_FILES_DIR")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .ok_or_else(unreachable)
}
/// Only the database-selected host can contribute the name. The public request never contains a socket path.
#[cfg(unix)]
pub(super) async fn connect(
    root: &Path,
    host: Uuid,
    device: bool,
) -> std::io::Result<Stream> {
    Ok(Box::new(
        tokio::net::UnixStream::connect(
            root.join(".browser-live")
                .join(format!("{host}.{}", if device { "pc" } else { "sock" })),
        )
        .await?,
    ))
}
#[cfg(windows)]
pub(super) async fn connect(
    root: &Path,
    host: Uuid,
    device: bool,
) -> std::io::Result<Stream> {
    use sha2::{Digest, Sha256};
    use tokio::net::windows::named_pipe::ClientOptions;
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    let suffix = u64::from_be_bytes(hash[..8].try_into().expect("digest prefix"));
    let name = format!(
        r"\\.\pipe\homelab-browser-{suffix:016x}-{host}{}",
        if device { "-pc" } else { "" }
    );
    Ok(Box::new(ClientOptions::new().open(name)?))
}
#[derive(Deserialize, Clone, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(crate) struct QueryParams {
    pub(super) id: Uuid,
    pub(crate) epoch: Option<Uuid>,
    input: Option<String>,
    recipient: Option<Uuid>,
}
impl QueryParams {
    pub(crate) fn new(id: Uuid, epoch: Option<Uuid>) -> Self {
        Self {
            id,
            epoch,
            input: None,
            recipient: None,
        }
    }
    #[cfg(unix)]
    pub(crate) fn set_input(&mut self, recipient: Option<Uuid>, claim: bool) {
        self.input = Some(if claim { "claim" } else { "1" }.into());
        self.recipient = recipient;
    }
    #[cfg(unix)]
    pub(crate) fn recipient(&self) -> Option<Uuid> {
        self.recipient
    }
    pub(crate) fn input(&self) -> bool {
        matches!(self.input.as_deref(), Some("1" | "claim"))
    }
    pub(crate) fn claim_input(&self) -> bool {
        self.input.as_deref() == Some("claim")
    }
}
#[derive(Serialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(super) struct Identity {
    owner: String,
    access_id: Uuid,
    epoch: Option<Uuid>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    input_only: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    claim_input: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    recipient: Option<Uuid>,
}
#[derive(Clone, PartialEq)]
pub(crate) struct Route {
    pub(crate) host: Uuid,
    pub(crate) process: Uuid,
    pub(crate) desktop: Option<Uuid>,
    pub(crate) control: bool,
    /// Keys and pointer may be sent. On the server that needs no handover: the operator
    /// and Mira use the browser at the same time.
    pub(crate) input: bool,
    identity: Identity,
}
pub(crate) async fn route(
    pool: &PgPool,
    owner: &str,
    q: &QueryParams,
) -> Result<Route, Error> {
    let mut tx = pool.begin().await?;
    grants::lock(&mut tx, owner).await?;
    let a = grants::get(&mut tx, owner, q.id)
        .await?
        .ok_or_else(unreachable)?;
    let policy = a
        .try_get::<Option<Value>, _>("policy")?
        .unwrap_or(Value::Null);
    let sites = policy["origins"].as_array();
    if !a.try_get::<bool, _>("available")?
        || a.try_get::<String, _>("state")? != "active"
        || !sites.is_some_and(|s| {
            s.len() == 1
                && matches!(
                    s[0].as_str(),
                    Some("public-web" | "internet-web" | "connected-web")
                )
        })
    {
        return Err(Error::precondition(
            "Browser display is starting, stopped or changed.",
        ));
    }
    let epoch = a.try_get::<Option<Uuid>, _>("epoch")?;
    if q.epoch.is_some() && epoch != q.epoch {
        return Err(Error::conflict("Browser control changed."));
    }
    let human = a.try_get::<String, _>("controller")? == "human";
    let writable = q.epoch.is_some() && a.try_get::<String, _>("mode")? == "control";
    let control = writable && human;
    let (host,process,desktop):(Uuid,Uuid,Option<Uuid>)=sqlx::query_as("SELECT host_id,id,desktop_connection_id FROM mira_browser_processes WHERE access_id=$1 AND state='active' AND phase='created' AND lease_expires_at>clock_timestamp() AND (container_id IS NOT NULL OR desktop_connection_id IS NOT NULL)").bind(q.id).fetch_optional(&mut *tx).await?.ok_or_else(unreachable)?;
    let input = writable && (human || desktop.is_none());
    if q.input() && !input {
        return Err(Error::precondition(
            "Browser input requires operator control.",
        ));
    }
    tx.commit().await?;
    Ok(Route {
        host,
        process,
        desktop,
        control,
        input,
        identity: Identity {
            owner: owner.into(),
            access_id: q.id,
            epoch: q.epoch,
            input_only: q.input(),
            claim_input: q.claim_input(),
            recipient: q.input().then_some(q.recipient).flatten(),
        },
    })
}
impl Route {
    async fn start(&self, extra: Option<(&str, Value)>) -> Result<Stream, Error> {
        let mut stream = connect(&root()?, self.host, false)
            .await
            .map_err(|_| unreachable())?;
        let mut identity = json!(self.identity);
        if let Some((key, value)) = extra {
            identity[key] = value;
        }
        let mut line = serde_json::to_vec(&identity)?;
        line.push(b'\n');
        stream.write_all(&line).await.map_err(|_| unreachable())?;
        Ok(stream)
    }
    pub(super) async fn display(&self) -> Result<Stream, Error> {
        tokio::time::timeout(Duration::from_secs(2), self.start(None))
            .await
            .map_err(|_| unreachable())?
    }
    pub(super) async fn request(
        &self,
        key: &str,
        value: Value,
        limit: usize,
        timeout: Duration,
    ) -> Result<Value, Error> {
        tokio::time::timeout(timeout, async {
            let stream = self.start(Some((key, value))).await?;
            let mut bytes = Vec::new();
            BufReader::new(stream.take((limit + 1) as u64))
                .read_until(b'\n', &mut bytes)
                .await
                .map_err(|_| unreachable())?;
            if bytes.len() > limit || bytes.last() != Some(&b'\n') {
                return Err(unreachable());
            }
            serde_json::from_slice(&bytes).map_err(|_| unreachable())
        })
        .await
        .map_err(|_| unreachable())?
    }
}
