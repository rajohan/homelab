//! Private Docker connection for the isolated code and browser hosts.
pub mod browser;
pub mod display;
pub mod guest;
mod host;
mod slot;
pub mod stdout;
use crate::check::{
    ARTIFACT_BYTES, CHECK_MEMORY_GIB, CHECK_TMP_GIB, Egress, Input, Outcome, SANDBOX_CPUS,
};
pub use host::{Host, Network, Slot};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Method, Request, StatusCode, body::Bytes, header};
use hyper_util::rt::TokioIo;
use serde_json::{Value, json};
use std::{
    io,
    os::unix::fs::FileTypeExt,
    path::{Path, PathBuf},
    time::Duration,
};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::UnixStream,
    task::JoinSet,
    time::timeout,
};
use uuid::Uuid;

fn invalid() -> io::Error {
    io::Error::other("The isolated container or its local Docker connection changed.")
}
#[derive(Clone)]
pub struct Engine(PathBuf);
pub type Duplex = TokioIo<hyper::upgrade::Upgraded>;
pub struct CheckStream(Duplex);
impl From<Duplex> for CheckStream {
    fn from(stream: Duplex) -> Self {
        Self(stream)
    }
}
impl Engine {
    pub fn local(path: &Path) -> io::Result<Self> {
        if !path.is_absolute()
            || path.canonicalize()? != path
            || !path.symlink_metadata()?.file_type().is_socket()
        {
            return Err(invalid());
        }
        Ok(Self(path.to_owned()))
    }
    async fn request(
        &self,
        method: Method,
        route: &str,
        body: Option<Value>,
        upgrade: bool,
    ) -> io::Result<(hyper::Response<hyper::body::Incoming>, JoinSet<()>)> {
        let io = TokioIo::new(UnixStream::connect(&self.0).await?);
        let (mut sender, conn) = hyper::client::conn::http1::handshake(io)
            .await
            .map_err(|_| invalid())?;
        let mut task = JoinSet::new();
        task.spawn(async {
            let _ = conn.with_upgrades().await;
        });
        let mut request = Request::builder()
            .method(method)
            .uri(format!("/v1.45{route}"))
            .header(header::HOST, "localhost");
        if upgrade {
            request = request
                .header(header::CONNECTION, "Upgrade")
                .header(header::UPGRADE, "tcp");
        }
        let bytes = match body {
            Some(body) => {
                request = request.header(header::CONTENT_TYPE, "application/json");
                serde_json::to_vec(&body)?
            }
            None => vec![],
        };
        let response = sender
            .send_request(
                request
                    .body(Full::new(Bytes::from(bytes)))
                    .map_err(|_| invalid())?,
            )
            .await
            .map_err(|_| invalid())?;
        Ok((response, task))
    }
    async fn json(
        &self,
        method: Method,
        route: &str,
        body: Option<Value>,
    ) -> io::Result<(StatusCode, Value)> {
        timeout(Duration::from_secs(10), async {
            let (response, _driver) = self.request(method, route, body, false).await?;
            let status = response.status();
            let bytes = Limited::new(response.into_body(), 256 << 10)
                .collect()
                .await
                .map_err(|_| invalid())?
                .to_bytes();
            let body = if bytes.is_empty() {
                Value::Null
            } else {
                serde_json::from_slice(&bytes)?
            };
            Ok((status, body))
        })
        .await
        .map_err(|_| {
            io::Error::new(io::ErrorKind::TimedOut, "Local Docker response timed out.")
        })?
    }
    async fn get(&self, route: &str) -> io::Result<Value> {
        let (status, body) = self.json(Method::GET, route, None).await?;
        if status != StatusCode::OK {
            return Err(invalid());
        }
        Ok(body)
    }
    /// Files in the container's tmpfs count against `memory_gib` together with its processes.
    fn isolated_config(slot: &Egress, tmp_gib: u8, memory_gib: u8) -> Value {
        let memory = u64::from(memory_gib) << 30;
        json!({"AutoRemove":false,"Init":true,"NetworkMode":slot.network_id,"Dns":["127.0.0.1"],"ReadonlyRootfs":true,"CapDrop":["ALL"],"SecurityOpt":["no-new-privileges:true"],"Memory":memory,"MemorySwap":memory,"NanoCpus":u64::from(SANDBOX_CPUS) * 1_000_000_000,"PidsLimit":1024,"Tmpfs":{"/tmp":format!("rw,nosuid,nodev,exec,size={tmp_gib}g,mode=1777")},"LogConfig":{"Type":"none","Config":{}},"RestartPolicy":{"Name":"no","MaximumRetryCount":0},"Binds":[],"PortBindings":{}})
    }
    pub async fn create_check(
        &self,
        job: Uuid,
        image: &str,
        slot: &Egress,
    ) -> io::Result<Creation> {
        if !slot.valid() || !image.strip_prefix("sha256:").is_some_and(crate::valid_hash)
        {
            return Err(invalid());
        }
        // The checkout, dependencies and build output took 5.3 GiB of temporary storage on
        // 10 December and no longer fitted in 6 GiB a day later. The check gets 8 GiB for
        // its compilers and tools on top of the storage.
        let spec = json!({"Image":image,"User":"65534:65534","WorkingDir":"/tmp","Entrypoint":["/usr/bin/timeout"],"Cmd":["--signal=KILL","660s","/opt/homelab/check","--stdio"],"Labels":{"io.homelab.mira.code-owner":job},"OpenStdin":true,"StdinOnce":true,"Tty":false,"AttachStdin":true,"AttachStdout":true,"AttachStderr":false,"NetworkDisabled":false,"Env":["HOMELAB_MIRA_LOCAL_EGRESS=public","HOMELAB_MIRA_SANDBOX_PROFILE=homelab-check-v3"],
        "HostConfig":Self::isolated_config(slot, CHECK_TMP_GIB, CHECK_MEMORY_GIB)});
        self.create(&format!("mira-code-{job}"), spec).await
    }
    async fn create(&self, name: &str, spec: Value) -> io::Result<Creation> {
        let (status, body) = self
            .json(
                Method::POST,
                &format!("/containers/create?name={name}"),
                Some(spec),
            )
            .await?;
        match status {
            StatusCode::CREATED => Ok(Creation::Created(
                body["Id"]
                    .as_str()
                    .filter(|s| crate::valid_hash(s))
                    .ok_or_else(invalid)?
                    .to_owned(),
            )),
            StatusCode::BAD_REQUEST | StatusCode::NOT_FOUND | StatusCode::CONFLICT => {
                Ok(Creation::Rejected)
            }
            _ => Err(invalid()),
        }
    }
    pub fn container<'a>(
        &'a self,
        kind: ContainerKind,
        owner: Uuid,
        image: &'a str,
    ) -> OwnedContainer<'a> {
        OwnedContainer {
            engine: self,
            kind,
            owner,
            image,
        }
    }
    /// Check the same immutable ID and its owner before removal and until it disappears.
    async fn remove_owned<F: Future<Output = io::Result<bool>>>(
        &self,
        id: &str,
        present: impl Fn() -> F,
    ) -> io::Result<()> {
        if !crate::valid_hash(id) {
            return Err(invalid());
        }
        if !present().await? {
            return Ok(());
        }
        let (status, body) = self
            .json(
                Method::DELETE,
                &format!("/containers/{id}?force=1&v=1"),
                None,
            )
            .await?;
        if status == StatusCode::CONFLICT
            && body["message"]
                == format!("removal of container {id} is already in progress")
        {
            // An AutoRemove guest can exit while the host is closing its channel.
            // Confirm removal of this exact container without issuing another DELETE.
            return timeout(Duration::from_secs(2), async {
                while present().await? {
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
                Ok(())
            })
            .await
            .map_err(|_| io::ErrorKind::TimedOut)?;
        }
        if !matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_FOUND)
            || present().await?
        {
            return Err(invalid());
        }
        Ok(())
    }
    async fn attached(&self, route: &str, body: Option<Value>) -> io::Result<Duplex> {
        timeout(Duration::from_secs(10), async {
            let (response, _driver) =
                self.request(Method::POST, route, body, true).await?;
            if response.status() != StatusCode::SWITCHING_PROTOCOLS
                || !response
                    .headers()
                    .get(header::UPGRADE)
                    .is_some_and(|h| h.as_bytes().eq_ignore_ascii_case(b"tcp"))
            {
                return Err(invalid());
            }
            Ok(TokioIo::new(
                hyper::upgrade::on(response).await.map_err(|_| invalid())?,
            ))
        })
        .await
        .map_err(|_| {
            io::Error::new(io::ErrorKind::TimedOut, "Docker attach timed out.")
        })?
    }
}

#[derive(Clone, Copy)]
pub enum ContainerKind {
    Code,
    Browser,
}
impl ContainerKind {
    fn prefix(self) -> &'static str {
        match self {
            Self::Code => "mira-code",
            Self::Browser => "mira-browser",
        }
    }
    fn label(self) -> &'static str {
        match self {
            Self::Code => "io.homelab.mira.code-owner",
            Self::Browser => "io.homelab.mira.browser-owner",
        }
    }
}
/// Lifecycle operations stay bound to the captured owner, immutable image and container ID.
pub struct OwnedContainer<'a> {
    engine: &'a Engine,
    kind: ContainerKind,
    owner: Uuid,
    image: &'a str,
}
impl OwnedContainer<'_> {
    fn owns(&self, item: &Value) -> bool {
        item["Image"] == self.image
            && item["Config"]["Labels"][self.kind.label()] == self.owner.to_string()
    }
    pub async fn inspect(&self, id: Option<&str>) -> io::Result<Option<String>> {
        if id.is_some_and(|id| !crate::valid_hash(id)) {
            return Err(invalid());
        }
        let name = format!("{}-{}", self.kind.prefix(), self.owner);
        let reference = id.unwrap_or(&name);
        let (status, body) = self
            .engine
            .json(Method::GET, &format!("/containers/{reference}/json"), None)
            .await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(None);
        }
        let actual = body["Id"]
            .as_str()
            .filter(|s| crate::valid_hash(s))
            .ok_or_else(invalid)?;
        if status != StatusCode::OK
            || id.is_some_and(|id| id != actual)
            || !self.owns(&body)
        {
            return Err(invalid());
        }
        Ok(Some(actual.to_owned()))
    }
    pub async fn remove(&self, id: &str) -> io::Result<()> {
        self.engine
            .remove_owned(id, || async { Ok(self.inspect(Some(id)).await?.is_some()) })
            .await
    }
    pub async fn start(&self, id: &str) -> io::Result<()> {
        if self.inspect(Some(id)).await?.is_none() {
            return Err(invalid());
        }
        let (status, _) = self
            .engine
            .json(Method::POST, &format!("/containers/{id}/start"), None)
            .await?;
        if status != StatusCode::NO_CONTENT {
            return Err(invalid());
        }
        Ok(())
    }
    pub async fn attach(&self, id: &str) -> io::Result<Duplex> {
        if self.inspect(Some(id)).await?.is_none() {
            return Err(invalid());
        }
        self.engine
            .attached(
                &format!("/containers/{id}/attach?stream=1&stdin=1&stdout=1&stderr=0"),
                None,
            )
            .await
    }
}
pub enum Creation {
    Created(String),
    Rejected,
}
impl CheckStream {
    pub async fn execute(mut self, input: &Input) -> io::Result<Outcome> {
        input
            .request
            .validate_input(input.input.as_deref().map(str::as_bytes))
            .map_err(io::Error::other)?;
        let mut line = serde_json::to_vec(input)?;
        line.push(b'\n');
        self.0.write_all(&line).await?;
        self.0.flush().await?;
        let mut data = Vec::new();
        let limit = 24 * ARTIFACT_BYTES + 16384;
        loop {
            let bytes = stdout::frame_len(&mut self.0)
                .await?
                .ok_or(io::ErrorKind::UnexpectedEof)?;
            let end = data
                .len()
                .checked_add(bytes)
                .filter(|&n| n <= limit)
                .ok_or_else(invalid)?;
            let start = data.len();
            data.resize(end, 0);
            self.0.read_exact(&mut data[start..end]).await?;
            if data[start..].contains(&b'\n') {
                if data.last() != Some(&b'\n') {
                    return Err(invalid());
                }
                let result: Outcome = serde_json::from_slice(&data)?;
                result.validate(&input.request).map_err(io::Error::other)?;
                return Ok(result);
            }
        }
    }
}
