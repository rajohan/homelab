//! Single-flight guest JSONL over Docker's multiplexed stdout. Dropping a pending call retires its channel.
use crate::Error;
use homelab_workspace::engine::Duplex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{io, process::Stdio, time::Duration};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    process::Command,
    time::timeout,
};

const FRAME: usize = 4 << 20;
const PROFILE: usize = 25 << 20;
const PART: usize = 32 << 10;

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid private browser reply.")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Reply {
    id: u64,
    result: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    checkpoint: Part,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Part {
    data: String,
    last: bool,
}

pub(super) struct ServerChannel {
    io: BufReader<Duplex>,
    remaining: usize,
    sequence: u64,
    pending: Option<u64>,
}
impl ServerChannel {
    pub(super) fn new(io: Duplex) -> Self {
        Self {
            io: BufReader::new(io),
            remaining: 0,
            sequence: 0,
            pending: None,
        }
    }
    async fn line(&mut self, max: usize) -> io::Result<Vec<u8>> {
        let mut line = Vec::new();
        loop {
            if self.remaining == 0 {
                let mut header = [0; 8];
                self.io.read_exact(&mut header).await?;
                let length =
                    u32::from_be_bytes(header[4..].try_into().expect("Docker length"))
                        as usize;
                if header[..4] != [1, 0, 0, 0] || !(1..=FRAME).contains(&length) {
                    return Err(invalid());
                }
                self.remaining = length;
            }
            let bytes = self.io.fill_buf().await?;
            if bytes.is_empty() {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            let available = &bytes[..bytes.len().min(self.remaining)];
            let newline = available.iter().position(|b| *b == b'\n');
            let used = newline.unwrap_or(available.len());
            if used + line.len() > max {
                return Err(invalid());
            }
            line.extend_from_slice(&available[..used]);
            let consumed = used + usize::from(newline.is_some());
            self.io.consume(consumed);
            self.remaining -= consumed;
            if newline.is_some() {
                return Ok(line);
            }
        }
    }
    pub(super) async fn request(
        &mut self,
        method: &str,
        params: Value,
    ) -> io::Result<Value> {
        if self.pending.is_some() {
            return Err(invalid());
        }
        self.sequence = self.sequence.checked_add(1).ok_or_else(invalid)?;
        let id = self.sequence;
        let mut request = serde_json::to_vec(
            &json!({"id":id,"body":{"method":method,"params":params}}),
        )?;
        request.push(b'\n');
        if request.len() > 64 << 10 {
            return Err(invalid());
        }
        self.pending = Some(id);
        let limit = if method == "initialize" { 60 } else { 30 };
        timeout(Duration::from_secs(limit), async {
            self.io.get_mut().write_all(&request).await?;
            self.io.get_mut().flush().await?;
            let reply: Reply = serde_json::from_slice(&self.line(FRAME).await?)?;
            if reply.id != id || self.remaining != 0 {
                return Err(invalid());
            }
            self.pending = None;
            Ok(reply.result)
        })
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
    }
    pub(super) async fn restore(&mut self, snapshot: Option<&str>) -> io::Result<()> {
        let data = snapshot.unwrap_or_default();
        if snapshot.is_some() {
            validate_profile(data).await?;
        }
        if data.is_empty() {
            if self
                .request("profile", json!({"data":"","last":true}))
                .await?
                != json!({"accepted":true})
            {
                return Err(invalid());
            }
        } else {
            let mut parts = data.as_bytes().chunks(PART).peekable();
            while let Some(bytes) = parts.next() {
                let value = std::str::from_utf8(bytes).map_err(|_| invalid())?;
                if self
                    .request(
                        "profile",
                        json!({"data":value,"last":parts.peek().is_none()}),
                    )
                    .await?
                    != json!({"accepted":true})
                {
                    return Err(invalid());
                }
            }
        }
        Ok(())
    }
    pub(super) async fn close(mut self, saved: bool) -> io::Result<Option<String>> {
        timeout(Duration::from_millis(4500), async {
            self.io.get_mut().shutdown().await?;
            if !saved {
                return Ok(None);
            }
            let mut data = String::new();
            loop {
                // A request cancelled mid-read may have consumed part of a reply. Invalid or
                // incomplete output must leave the last durable checkpoint intact.
                let bytes = self
                    .line(if self.pending.is_some() {
                        FRAME
                    } else {
                        PART + 256
                    })
                    .await?;
                if let Some(id) = self.pending.take()
                    && let Ok(reply) = serde_json::from_slice::<Reply>(&bytes)
                {
                    if reply.id != id {
                        return Err(invalid());
                    }
                    continue;
                }
                let part = serde_json::from_slice::<Checkpoint>(&bytes)?.checkpoint;
                if part.data.len() > PART
                    || data.len() + part.data.len() > PROFILE
                    || (!part.last && part.data.is_empty())
                {
                    return Err(invalid());
                }
                data.push_str(&part.data);
                if part.last {
                    validate_profile(&data).await?;
                    return Ok(Some(data));
                }
            }
        })
        .await
        .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))?
    }
}
pub(super) enum Channel {
    Local(ServerChannel),
    Windows {
        link: super::desktop::Link,
        pool: sqlx::PgPool,
        lease: Box<super::lease::Lease>,
        operator_epoch: Option<uuid::Uuid>,
        page_input: bool,
        page_origin: Option<(uuid::Uuid, String)>,
    },
}
impl Channel {
    pub fn local(io: Duplex) -> Self {
        Self::Local(ServerChannel::new(io))
    }
    pub fn windows(
        link: super::desktop::Link,
        pool: &sqlx::PgPool,
        lease: &super::lease::Lease,
    ) -> Self {
        Self::Windows {
            link,
            pool: pool.clone(),
            lease: Box::new(lease.clone()),
            operator_epoch: None,
            page_input: false,
            page_origin: None,
        }
    }
    pub async fn initialize(&mut self, mut grant: Value) -> Result<(), Error> {
        let windows = matches!(self, Self::Windows { .. });
        if windows {
            grant["pageInput"] = json!(true);
        }
        let driver = self.request("initialize", grant).await?;
        if driver == json!({"version":1,"driver":"chromium-live-3"}) {
            return Ok(());
        }
        if let Self::Windows { page_input, .. } = self
            && driver == json!({"version":1,"driver":"chromium-live-3","pageInput":true})
        {
            *page_input = true;
            return Ok(());
        }
        Err(Error::precondition(
            "The browser guest reported an unsupported protocol.",
        ))
    }
    pub fn page_origin(&self, epoch: uuid::Uuid) -> Option<&str> {
        match self {
            Self::Windows {
                page_origin: Some((bound, origin)),
                ..
            } if *bound == epoch => Some(origin),
            _ => None,
        }
    }
    pub fn chunk_size(&self) -> usize {
        match self {
            Self::Local(_) => 24 * 1024,
            Self::Windows { .. } => 192 * 1024,
        }
    }
    fn failure(&self, method: &str, error: io::Error) -> Error {
        // Include the trusted operation name and OS error kind, never page data or native error text.
        let host = match self {
            Self::Windows { .. } => "Windows",
            Self::Local(_) => "server",
        };
        Error::precondition(&format!(
            "The {host} browser could not complete {method} ({:?}).",
            error.kind()
        ))
    }
    pub async fn synchronize(&mut self) -> Result<bool, Error> {
        match self {
            Self::Local(_) => Ok(true),
            Self::Windows { .. } => self
                .send("synchronize", json!({}), None)
                .await
                .map(|reply| reply.is_some())
                .map_err(|e| self.failure("synchronize", e)),
        }
    }
    pub async fn request(&mut self, method: &str, params: Value) -> Result<Value, Error> {
        self.send(method, params, None)
            .await
            .map_err(|e| self.failure(method, e))?
            .ok_or_else(|| Error::conflict("The Windows browser declined the operation."))
    }
    /// A matched negative reply is a missed observation. A lost transport or grant still fences the session.
    pub async fn workspace(&mut self) -> Result<Option<Value>, Error> {
        self.send("workspace", json!({}), None)
            .await
            .map(|v| v.filter(|strip| !strip.is_null()))
            .map_err(|e| self.failure("workspace", e))
    }
    pub async fn file_gesture(
        &mut self,
        epoch: Option<uuid::Uuid>,
    ) -> Result<Option<Value>, Error> {
        self.send("fileGesture", json!({"epoch":epoch}), None)
            .await
            .map_err(|e| self.failure("fileGesture", e))
    }
    pub async fn apply(
        &mut self,
        params: Value,
        epoch: uuid::Uuid,
        origin: Option<&str>,
    ) -> Result<Value, Error> {
        self.send("act", params, Some((epoch, origin)))
            .await
            .map_err(|e| self.failure("act", e))?
            .ok_or_else(|| Error::conflict("The Windows browser declined the operation."))
    }
    async fn send(
        &mut self,
        method: &str,
        params: Value,
        action: Option<(uuid::Uuid, Option<&str>)>,
    ) -> io::Result<Option<Value>> {
        match self {
            Self::Local(local) => local.request(method, params).await.map(Some),
            Self::Windows {
                link,
                pool,
                lease,
                operator_epoch,
                page_input,
                page_origin,
            } => {
                use sqlx::Row;
                if !link.alive() {
                    return Err(io::ErrorKind::NotConnected.into());
                }
                if !link.ready()? {
                    return Ok(None);
                }
                let mut tx = pool.begin().await.map_err(|_| invalid())?;
                let row = lease.authority(&mut tx).await.map_err(|_| invalid())?;
                if let Some(approval) = params.get("chatApproval") {
                    let grant =
                        json!({"origin":params["chatOrigin"],"approval":approval});
                    super::files::approval(&mut tx, lease, &grant)
                        .await
                        .map_err(|_| invalid())?;
                }
                let current = row
                    .try_get::<String, _>("controller")
                    .map_err(|_| invalid())?
                    == "human";
                let epoch = row
                    .try_get::<uuid::Uuid, _>("epoch")
                    .map_err(|_| invalid())?;
                let protected = row
                    .try_get::<Option<sqlx::types::Json<[String; 2]>>, _>(
                        "protected_origins",
                    )
                    .map_err(|_| invalid())?;
                tx.commit().await.map_err(|_| invalid())?;
                // The companion allows its WebView2 worker twelve seconds per RPC. Include
                // time for the matching poll to reach us after a cold window or capture.
                let limit =
                    Duration::from_secs(if method == "initialize" { 30 } else { 15 });
                if current
                    || protected.is_none()
                    || page_origin.as_ref().is_some_and(|(e, _)| *e != epoch)
                {
                    *page_origin = None;
                }
                let next_operator = current.then_some(epoch);
                if method != "initialize" && *operator_epoch != next_operator {
                    let mut control = json!({"human":current});
                    if let Some(epoch) = next_operator {
                        control["epoch"] = json!(epoch);
                    }
                    let bind = *page_input && !current && protected.is_some();
                    if bind {
                        control["pageInput"] = json!(true);
                    }
                    let reply = link
                        .send("control", control, limit)
                        .await?
                        .ok_or_else(invalid)?;
                    if bind && let Some(origin) = reply.get("pageOrigin") {
                        let raw = origin.as_str().ok_or_else(invalid)?;
                        let url = homelab_browser::website(raw, &lease.scope)
                            .ok_or_else(invalid)?;
                        if reply != json!({"ok":true,"pageOrigin":raw})
                            || url.scheme() != "https"
                            || url.origin().ascii_serialization() != raw
                        {
                            return Err(invalid());
                        }
                        if protected
                            .as_ref()
                            .is_some_and(|sites| sites.iter().all(|site| site != raw))
                        {
                            *page_origin = Some((epoch, raw.to_owned()));
                        }
                    } else if reply != json!({"ok":true}) {
                        return Err(invalid());
                    }
                    *operator_epoch = next_operator;
                }
                if let Some((bound_epoch, origin)) = action
                    && (current
                        || epoch != bound_epoch
                        || origin.is_some_and(|site| {
                            page_origin
                                .as_ref()
                                .is_none_or(|(e, bound)| *e != epoch || bound != site)
                        }))
                {
                    return Err(invalid());
                }
                if let Some(origin) = params.get("pageOrigin")
                    && !(method == "observe"
                        && !current
                        && protected.is_some()
                        && page_origin
                            .as_ref()
                            .is_some_and(|(_, bound)| origin == bound.as_str()))
                {
                    return Err(invalid());
                }
                if method == "synchronize" {
                    return Ok(Some(Value::Null));
                }
                link.send(method, params, limit).await
            }
        }
    }
    pub async fn close(self, saved: bool) -> io::Result<Option<String>> {
        match self {
            Self::Local(local) => local.close(saved).await,
            Self::Windows { .. } => Ok(None),
        }
    }
}
async fn validate_profile(data: &str) -> io::Result<()> {
    if data.is_empty() || data.len() > PROFILE || !data.is_ascii() {
        return Err(invalid());
    }
    let mut child = Command::new("/usr/local/bin/mira-browser")
        .args(["profile", "validate"])
        .kill_on_drop(true)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdin = child.stdin.take().ok_or_else(invalid)?;
    stdin.write_all(data.as_bytes()).await?;
    drop(stdin);
    if !child.wait().await?.success() {
        return Err(invalid());
    }
    Ok(())
}
