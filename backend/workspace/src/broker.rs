//! Controller side of the private Main workspace protocol.
use crate::{Plan, commit_id, repo_path};
use http_body_util::{BodyExt, Full, Limited};
use hyper::{Request, StatusCode, body::Bytes, header};
use hyper_util::rt::TokioIo;
use serde::{Deserialize, Serialize};
use std::{io, time::Duration};
use tokio::{net::UnixStream, task::JoinSet, time::timeout};
use uuid::Uuid;

/// A single reviewed shell call in a disposable public guest. The broker
/// compares the command with the original tool receipt before starting it.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    pub receipt: Uuid,
    pub command: String,
}

/// The private broker's socket, which the executor reaches the Main workspace through.
pub const BROKER: &str = "/run/mira-workspace/broker.sock";
pub const CWD: &str = "/workspace/repo";
/// How many workspaces the broker keeps open at once on one host: one for each operator
/// run that opened one, shared with the agents it delegates to.
pub const WORKSPACES: usize = 3;

/// Why the broker opens no workspace now. It answers 409 with this document.
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Busy {
    pub reason: Reason,
    /// The runs whose workspaces the request waits for, the longest-held first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub holders: Vec<Holder>,
}
#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Reason {
    /// Every workspace is held.
    Full,
    /// An earlier run of the conversation still holds its workspace, or is saving it.
    Conversation,
    /// A code check or another workspace's preparation kept the network.
    Network,
    /// A release or host maintenance is under way.
    Draining,
    /// The run a delegated run's assignment came from has no workspace open.
    Unopened,
}
#[derive(Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Holder {
    pub run: Uuid,
    /// How long the run has held its workspace.
    pub seconds: u64,
}
impl std::fmt::Display for Busy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("The Main workspace is busy.")
    }
}
impl std::error::Error for Busy {}
impl Busy {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let busy: Self = serde_json::from_slice(bytes).ok()?;
        (busy.holders.len() <= WORKSPACES).then_some(busy)
    }
    /// What the broker said it waits for, when `error` is its busy answer.
    pub fn of(error: &io::Error) -> Option<&Self> {
        error.get_ref()?.downcast_ref()
    }
}

pub struct Lease {
    run: Uuid,
    token: Uuid,
    checkout: Option<String>,
    needs_close: bool,
}

fn unavailable() -> io::Error {
    io::Error::other("Main did not confirm the workspace operation.")
}

#[derive(Deserialize)]
struct Checkout {
    cwd: String,
    commit: String,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SnapshotProblem {
    snapshot_issue: Issue,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Issue {
    reason: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}
impl Issue {
    fn message(&self) -> Option<&'static str> {
        Some(match self.reason.as_str() {
            "base" => "The selected base commit is unavailable in this workspace.",
            "binary" => {
                "Only UTF-8 text files without binary control bytes can be published."
            }
            "mode" => "The publication check cannot capture a file mode change.",
            "type" => "Only regular text files can be published.",
            "path" => "The change contains a path unsupported by the publication check.",
            "count" => "The publication check accepts up to 20 changed paths per plan.",
            "size" => "A source file exceeds the 16 MiB limit per path.",
            "tree" => {
                "The selected source files exceed the 32 MiB limit. Split the change."
            }
            "plan" => {
                "The edit plan exceeds the checked text limits. Split it into smaller changes."
            }
            "empty" => "The workspace has no changes relative to this commit.",
            _ => return None,
        })
    }
}
impl SnapshotProblem {
    pub fn parse(bytes: &[u8]) -> Option<Self> {
        if bytes.len() > 2048 {
            return None;
        }
        let problem: Self = serde_json::from_slice(bytes).ok()?;
        problem.snapshot_issue.message()?;
        if problem
            .snapshot_issue
            .path
            .as_deref()
            .is_some_and(|p| !repo_path(p))
        {
            return None;
        }
        Some(problem)
    }
}
fn capture_error(bytes: &[u8]) -> io::Error {
    let fallback = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "Main could not capture this workspace change.",
        )
    };
    let Some(SnapshotProblem {
        snapshot_issue: issue,
    }) = SnapshotProblem::parse(bytes)
    else {
        return fallback();
    };
    let Some(text) = issue.message() else {
        return fallback();
    };
    let text = match issue.path {
        Some(path) if repo_path(&path) => format!("{text} Path: {path}"),
        None => text.to_owned(),
        _ => return fallback(),
    };
    io::Error::new(io::ErrorKind::InvalidInput, text)
}

/// Original validated document and its paths, in the same order as the guest's edit plan.
pub struct Snapshot {
    pub document: Bytes,
    pub paths: Vec<String>,
}

impl Lease {
    pub fn new(run: Uuid, token: Uuid) -> Self {
        Self {
            run,
            token,
            checkout: None,
            needs_close: false,
        }
    }

    async fn post(
        &self,
        path: &'static str,
        body: Bytes,
        seconds: u64,
        limit: usize,
    ) -> io::Result<(StatusCode, Bytes)> {
        timeout(Duration::from_secs(seconds), async {
            let socket = UnixStream::connect(BROKER).await?;
            let (mut client, connection) =
                hyper::client::conn::http1::handshake(TokioIo::new(socket))
                    .await
                    .map_err(|_| unavailable())?;
            // A cancelled prepare must close its Unix socket even while the broker is still starting the guest.
            let mut driver = JoinSet::new();
            driver.spawn(connection);
            let request = Request::post(path)
                .header(header::HOST, "localhost")
                .header(header::AUTHORIZATION, format!("Bearer {}", self.token))
                .header("X-Mira-Run", self.run.to_string())
                .header(header::CONTENT_TYPE, "application/json")
                .body(Full::new(body))
                .map_err(|_| unavailable())?;
            let response = client
                .send_request(request)
                .await
                .map_err(|_| unavailable())?;
            let status = response.status();
            if status == StatusCode::CONFLICT {
                // A workspace that does not open says what it waits for.
                let bytes = Limited::new(response.into_body(), 2048)
                    .collect()
                    .await
                    .map(|b| b.to_bytes())
                    .unwrap_or_default();
                let kind = io::ErrorKind::WouldBlock;
                return Err(match Busy::parse(&bytes) {
                    Some(busy) => io::Error::new(kind, busy),
                    None => io::Error::new(
                        kind,
                        "The Main workspace is busy or no longer ready.",
                    ),
                });
            }
            if !status.is_success()
                && !(path == "/snapshot" && status == StatusCode::UNPROCESSABLE_ENTITY)
            {
                if status == StatusCode::FORBIDDEN {
                    return Err(io::Error::new(
                        io::ErrorKind::PermissionDenied,
                        "Access to the Main workspace expired or was paused.",
                    ));
                }
                return Err(unavailable());
            }
            let limit = if status.is_success() { limit } else { 2048 };
            let bytes = Limited::new(response.into_body(), limit)
                .collect()
                .await
                .map_err(|_| unavailable())?
                .to_bytes();
            Ok((status, bytes))
        })
        .await
        .map_err(|_| {
            io::Error::new(io::ErrorKind::TimedOut, "Main workspace request timed out.")
        })?
    }

    /// Whether the current run has opened its workspace successfully.
    pub fn prepared(&self) -> bool {
        self.checkout.is_some()
    }

    pub async fn prepare(&mut self) -> io::Result<&str> {
        if self.checkout.is_none() {
            self.needs_close = true;
            // The broker may wait two minutes for the network before it prepares the guest.
            let (status, bytes) = self.post("/prepare", Bytes::new(), 300, 4096).await?;
            let checkout: Checkout =
                serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
            if status != StatusCode::OK
                || checkout.cwd != CWD
                || !commit_id(&checkout.commit)
            {
                return Err(unavailable());
            }
            self.checkout = Some(checkout.commit);
        }
        self.checkout.as_deref().ok_or_else(unavailable)
    }

    pub async fn snapshot(&self, commit: &str) -> io::Result<Snapshot> {
        if self.checkout.is_none() || !commit_id(commit) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Open the workspace and choose the full base commit.",
            ));
        }
        let body = serde_json::json!({"commit":commit}).to_string();
        let (status, bytes) = self
            .post("/snapshot", Bytes::from(body), 60, (1 << 20) + 1)
            .await?;
        if status == StatusCode::UNPROCESSABLE_ENTITY {
            return Err(capture_error(&bytes));
        }
        if status != StatusCode::OK {
            return Err(unavailable());
        }
        let document = bytes
            .strip_suffix(b"\n")
            .map_or_else(|| bytes.clone(), |s| bytes.slice(..s.len()));
        let plan = Plan::parse(&document, commit)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
        Ok(Snapshot {
            document,
            paths: plan.files.iter().map(|f| f.path().to_owned()).collect(),
        })
    }

    /// Issue a separate public command on the current workspace lease.
    pub async fn network(&self, call: Network) -> io::Result<Bytes> {
        if self.checkout.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Open the Main workspace first.",
            ));
        }
        let data = serde_json::to_vec(&call).map_err(io::Error::other)?;
        let (status, bytes) = self
            .post("/network", Bytes::from(data), 150, crate::tool::REPLY_BYTES)
            .await?;
        if status == StatusCode::OK {
            Ok(bytes)
        } else {
            Err(unavailable())
        }
    }

    /// Run one Mira workspace tool call in the open checkout, and return its result
    /// document: what the call found or did, or `{"error": …}` for the model to read.
    pub async fn tool(&self, request: &crate::tool::Request) -> io::Result<Bytes> {
        if self.checkout.is_none() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Open the Main workspace with mira_code_workspace_open first.",
            ));
        }
        let body = serde_json::to_vec(request).map_err(io::Error::other)?;
        if body.len() > crate::tool::REQUEST_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!(
                    "One call carries at most {} MiB. Write a larger file in parts, or change it in several edits.",
                    crate::tool::REQUEST_BYTES >> 20
                ),
            ));
        }
        let (status, bytes) = self
            .post(
                "/tool",
                Bytes::from(body),
                crate::tool::CALL_SECONDS + 30,
                crate::tool::REPLY_BYTES,
            )
            .await?;
        if status != StatusCode::OK {
            return Err(unavailable());
        }
        Ok(bytes)
    }

    /// Checkpoint the guest before the parent run gives up its lease. Safe to retry after a lost response.
    pub async fn release(&mut self) -> io::Result<()> {
        if self.needs_close {
            let (status, _) = self.post("/close", Bytes::new(), 30, 0).await?;
            if status != StatusCode::NO_CONTENT {
                return Err(unavailable());
            }
            self.needs_close = false;
            self.checkout = None;
        }
        Ok(())
    }
}
