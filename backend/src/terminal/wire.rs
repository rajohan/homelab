//! Messages between the browser, the dashboard relay and the terminal host.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io;
use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt,
};
use uuid::Uuid;

/// WebSocket subprotocol for terminal sessions.
pub(crate) const PROTOCOL: &str = "homelab-terminal";
/// The largest terminal message in either direction.
pub(crate) const MAX_FRAME: usize = 64 * 1024;
const MAX_COLUMNS: u16 = 500;
const MAX_ROWS: u16 = 200;

/// A text message from the browser. Keyboard input travels in binary messages.
#[derive(Deserialize, JsonSchema)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
#[schemars(rename = "TerminalClientMessage")]
pub(crate) enum ClientMessage {
    /// Start a login shell on a configured target.
    Open {
        #[schemars(regex(pattern = r"^[a-z][a-z0-9-]{0,63}$"))]
        target: String,
        #[schemars(range(min = 1, max = 500))]
        cols: u16,
        #[schemars(range(min = 1, max = 200))]
        rows: u16,
        /// Identifies the browser view across its connections.
        view: Uuid,
        /// Counts the view's connection attempts. The terminal host refuses an attempt
        /// that is not newer than the one attached, because it may arrive late.
        attempt: u32,
    },
    /// Resume a detached shell after the last output byte the browser received.
    Attach {
        session: Uuid,
        offset: u64,
        #[schemars(range(min = 1, max = 500))]
        cols: u16,
        #[schemars(range(min = 1, max = 200))]
        rows: u16,
        /// The operator chose this shell, so it takes the shell from another view and
        /// input from the sign-in's other shells. Opening the page and reconnecting
        /// automatically send `false`, and are refused with `IN_USE` while another view
        /// holds this shell or another shell of the sign-in is attached.
        take: bool,
        /// Identifies the browser view across its connections.
        view: Uuid,
        /// Counts the view's connection attempts. The terminal host refuses an attempt
        /// that is not newer than the one attached, because it may arrive late.
        attempt: u32,
    },
    /// Change the terminal size.
    Resize {
        #[schemars(range(min = 1, max = 500))]
        cols: u16,
        #[schemars(range(min = 1, max = 200))]
        rows: u16,
    },
    /// The operator used the terminal: a key, a paste or the pointer. Only this keeps
    /// the shell from locking. Output, resizes and connection upkeep never count.
    Activity,
}

/// A text message to the browser. Terminal output travels in binary messages.
#[derive(Serialize, Deserialize, JsonSchema, Debug)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[schemars(rename = "TerminalServerMessage")]
pub(crate) enum ServerMessage {
    /// The shell is attached. Output continues from `offset`. `reset` means earlier
    /// output is no longer retained, so the browser clears its screen first.
    Ready {
        session: Uuid,
        target: String,
        label: String,
        offset: u64,
        reset: bool,
    },
    /// The SSH client exited. A missing code means it was stopped by a signal.
    Exit { code: Option<i32> },
    /// This view ended. Only `replaced` and `switched` leave the shell running.
    Closed {
        reason: CloseReason,
        /// With `switched`, the view whose shell took input. A page uses it to tell a
        /// late attempt of its own tabs from another window.
        view: Option<Uuid>,
    },
    /// The request failed. No shell is attached.
    Error { code: ErrorCode, message: String },
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TerminalCloseReason")]
pub(crate) enum CloseReason {
    /// Another view of the same sign-in took over the shell.
    Replaced,
    /// The same sign-in attached another shell. One shell per sign-in takes input.
    Switched,
    /// The dashboard sign-in ended, was revoked or could not be confirmed.
    SignedOut,
    /// The shell stayed disconnected longer than the reconnection window.
    Expired,
    /// The terminal host stopped.
    Stopped,
    /// The operator closed the shell's tab.
    Ended,
    /// The operator did not use the shell for a while. It keeps running and resumes
    /// after a recent security verification.
    Locked,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "TerminalErrorCode")]
pub(crate) enum ErrorCode {
    StepUpRequired,
    Unauthorized,
    Forbidden,
    NotFound,
    BadRequest,
    Busy,
    // Another view holds the shell, or another shell of the same sign-in has input.
    // Only an attach without `take` gets this, or an attempt the view has replaced.
    InUse,
    // The shell locked after its operator stopped using it. Only an attach the
    // operator chose unlocks it.
    Locked,
    Unavailable,
}

/// Targets this operator can open and their shells that can be resumed.
#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TerminalCatalog")]
pub(crate) struct Catalog {
    /// A terminal host is configured for this dashboard.
    pub configured: bool,
    /// This operator is allowed to open shells.
    pub granted: bool,
    pub targets: Vec<TargetSummary>,
    /// Running shells that belong to this dashboard sign-in.
    pub sessions: Vec<SessionSummary>,
    /// An attached shell locks after this many seconds without use. Absent when no
    /// terminal host is configured.
    pub idle_seconds: Option<u64>,
}

#[derive(Serialize, Deserialize, JsonSchema, Clone)]
#[schemars(rename = "TerminalTarget")]
pub(crate) struct TargetSummary {
    pub id: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[schemars(rename = "TerminalSession")]
pub(crate) struct SessionSummary {
    pub id: Uuid,
    pub target: String,
    pub label: String,
    /// A browser view is currently connected to this shell.
    pub attached: bool,
}

/// End a shell of this dashboard sign-in without attaching to it, such as one in a
/// tab in the background. Ending only takes access away, so it needs no recent MFA.
#[derive(Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(rename = "TerminalEnd")]
pub(crate) struct EndRequest {
    pub session: Uuid,
}

/// The first line the dashboard sends to the terminal host on a new connection.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub(crate) enum HostRequest {
    SshAccess {
        token: String,
        owner: String,
        task: Box<super::access::Task>,
    },
    Catalog {
        token: String,
        login: String,
    },
    Open {
        token: String,
        login: String,
        target: String,
        cols: u16,
        rows: u16,
        view: Uuid,
        attempt: u32,
    },
    Attach {
        token: String,
        login: String,
        session: Uuid,
        offset: u64,
        cols: u16,
        rows: u16,
        take: bool,
        view: Uuid,
        attempt: u32,
    },
    End {
        token: String,
        login: String,
        session: Uuid,
    },
    /// Read what the terminal host has recorded for the operations audit. `epoch` and
    /// `after` are the position the dashboard has stored; a host that restarted since
    /// then answers from its beginning.
    Journal {
        epoch: Option<Uuid>,
        after: u64,
    },
}

/// One audited event of a shell. It never carries input, output or credentials.
#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Record {
    /// The audit row's identifier, so storing a record twice changes nothing.
    pub id: Uuid,
    pub sequence: u64,
    pub session: Uuid,
    /// The operator's account identifier.
    pub owner: String,
    pub target: String,
    pub action: String,
    pub reason: String,
    /// Seconds since the Unix epoch on the terminal host.
    pub at: i64,
}

/// The terminal host's reply line. `Ready` is followed by binary frames.
#[derive(Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub(crate) enum HostReply {
    SshAccess {
        report: super::access::Report,
    },
    Catalog {
        granted: bool,
        targets: Vec<TargetSummary>,
        sessions: Vec<SessionSummary>,
        idle_seconds: u64,
    },
    Ready {
        session: Uuid,
        target: String,
        label: String,
        offset: u64,
        reset: bool,
    },
    Ended,
    Journal {
        /// Identifies this run of the terminal host.
        epoch: Uuid,
        records: Vec<Record>,
    },
    Error {
        code: ErrorCode,
        message: String,
    },
}

/// Frame kinds after `Ready`. Each frame is a kind byte, a big-endian u32 length and
/// at most [`MAX_FRAME`] payload bytes.
pub(crate) mod frame {
    /// Host to dashboard: terminal output.
    pub(crate) const OUTPUT: u8 = 0;
    /// Host to dashboard: a JSON [`super::ServerMessage`] that ends the view.
    pub(crate) const EVENT: u8 = 1;
    /// Dashboard to host: keyboard input.
    pub(crate) const INPUT: u8 = 0;
    /// Dashboard to host: columns and rows as two big-endian u16 values.
    pub(crate) const RESIZE: u8 = 1;
    /// Dashboard to host: the dashboard sign-in ended or was revoked.
    pub(crate) const REVOKE: u8 = 3;
    /// Dashboard to host: the operator used the terminal.
    pub(crate) const ACTIVITY: u8 = 4;
}

/// Accept only sizes a browser terminal can reasonably render.
pub(crate) fn size_ok(cols: u16, rows: u16) -> bool {
    (1..=MAX_COLUMNS).contains(&cols) && (1..=MAX_ROWS).contains(&rows)
}

pub(crate) fn encode_size(cols: u16, rows: u16) -> [u8; 4] {
    let mut bytes = [0; 4];
    bytes[..2].copy_from_slice(&cols.to_be_bytes());
    bytes[2..].copy_from_slice(&rows.to_be_bytes());
    bytes
}

#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn decode_size(bytes: &[u8]) -> Option<(u16, u16)> {
    let bytes: [u8; 4] = bytes.try_into().ok()?;
    let cols = u16::from_be_bytes([bytes[0], bytes[1]]);
    let rows = u16::from_be_bytes([bytes[2], bytes[3]]);
    size_ok(cols, rows).then_some((cols, rows))
}

pub(crate) async fn write_frame<W: AsyncWrite + Unpin>(
    writer: &mut W,
    kind: u8,
    payload: &[u8],
) -> io::Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let mut bytes = Vec::with_capacity(5 + payload.len());
    bytes.push(kind);
    bytes.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    bytes.extend_from_slice(payload);
    writer.write_all(&bytes).await?;
    writer.flush().await
}

/// Not cancellation-safe: read frames from a dedicated task.
pub(crate) async fn read_frame<R: AsyncRead + Unpin>(
    reader: &mut R,
) -> io::Result<(u8, Vec<u8>)> {
    let mut head = [0; 5];
    reader.read_exact(&mut head).await?;
    let length = u32::from_be_bytes([head[1], head[2], head[3], head[4]]) as usize;
    if length > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload).await?;
    Ok((head[0], payload))
}

pub(crate) async fn write_line<W: AsyncWrite + Unpin, T: Serialize>(
    writer: &mut W,
    value: &T,
) -> io::Result<()> {
    let mut line = serde_json::to_vec(value)?;
    line.push(b'\n');
    writer.write_all(&line).await?;
    writer.flush().await
}

pub(crate) async fn read_line<R: AsyncBufRead + Unpin, T: DeserializeOwned>(
    reader: &mut R,
    limit: usize,
) -> io::Result<T> {
    let mut line = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_until(b'\n', &mut line)
        .await?;
    if line.len() > limit || line.pop() != Some(b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    serde_json::from_slice(&line).map_err(|_| io::ErrorKind::InvalidData.into())
}
