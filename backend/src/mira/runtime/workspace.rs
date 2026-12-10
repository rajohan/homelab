//! Run-scoped access to the private Main checkout, for every provider. Model input never
//! chooses a broker endpoint. Mira's checkout tools run commands and edit files in the
//! checkout through a helper in the offline guest.
use crate::{
    Error,
    mira::{Operation, authority::RunPrincipal, executor::leases::Claim},
};
use homelab_workspace::tool;
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::sync::Arc;
use uuid::Uuid;

#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Open {}
#[derive(Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
struct Capture {
    #[schemars(regex(pattern = r"^[a-f0-9]{40}$"))]
    commit: String,
}
pub(in crate::mira) const OPS: &[Operation] = &[
    Operation::operator::<Open>(
        "mira_code_workspace_open",
        "Open the isolated Main checkout for Git, terminal and file edits. Source tasks start on current main with saved edits for that base. The checkout is then offline. Use the package and skill tools for upstream data, and the Main code check for dependency installation and verification. Use the returned commit for snapshots and skill plans. Work in it with the mira_checkout tools.",
    ),
    Operation::operator::<Capture>(
        "mira_code_workspace_snapshot",
        "Capture the checkout's edits against an exact base commit. Returns the immutable editsId and affected paths for checks and publication.",
    ),
    Operation::operator::<tool::Exec>(
        "mira_checkout_exec",
        "Run a bash command in the open Main checkout, such as git, cargo, bun or rg. The checkout is offline: use the package tools for upstream data and the Main code check for dependency installation and verification. Returns the exit code and the output, of which the start and end are kept when it is long. Deleted files and new files Git does not ignore become part of the checkout's edits, so remove temporary files you create there.",
    ),
    Operation::operator::<tool::Read>(
        "mira_checkout_read",
        "Read a text file in the open Main checkout, its lines numbered from 1. Read a long file in parts with offset and limit. A line longer than 2,000 characters is cut and listed in shortenedLines: read it whole with mira_checkout_exec.",
    ),
    Operation::operator::<tool::Write>(
        "mira_checkout_write",
        "Write a whole text file in the open Main checkout, creating it and its directories when needed. Prefer mira_checkout_edit to change part of an existing file. One call carries at most 1 MiB, so write a larger file in parts.",
    ),
    Operation::operator::<tool::Edit>(
        "mira_checkout_edit",
        "Replace exact text in a file in the open Main checkout. Read the file first; the text must match it exactly, and occur once unless replaceAll is set.",
    ),
    Operation::operator::<tool::Search>(
        "mira_checkout_search",
        "Search the open Main checkout's files with a regular expression. Returns matching lines as path:line:text.",
    ),
];

/// The workspace tools that run in the checkout through Mira's helper in the guest.
const TOOLS: [&str; 5] = [
    "mira_checkout_exec",
    "mira_checkout_read",
    "mira_checkout_write",
    "mira_checkout_edit",
    "mira_checkout_search",
];

tokio::task_local! { pub(in crate::mira) static CURRENT: Option<Arc<Worktree>>; }

pub(in crate::mira) struct Worktree {
    run: Uuid,
    #[cfg(unix)]
    lease: tokio::sync::Mutex<homelab_workspace::broker::Lease>,
}
fn unavailable() -> Error {
    Error::precondition("This run has no available Main workspace.")
}
#[cfg(unix)]
fn broker_error(error: std::io::Error) -> Error {
    use std::io::ErrorKind;
    match error.kind() {
        ErrorKind::PermissionDenied => {
            Error::forbidden("Access to the Main workspace expired or was paused.")
        }
        ErrorKind::WouldBlock => {
            Error::conflict("Another Main workspace operation is in progress.")
        }
        ErrorKind::InvalidInput => Error::bad(&error.to_string()),
        _ => Error::precondition("Main did not confirm this workspace operation."),
    }
}
pub(in crate::mira) fn offered(run: Uuid) -> bool {
    CURRENT
        .try_with(|w| w.as_ref().is_some_and(|w| w.run == run))
        .unwrap_or(false)
}
/// Whether `operation` is one of Mira's checkout tools.
pub(in crate::mira) fn is_tool(operation: &str) -> bool {
    TOOLS.contains(&operation)
}
impl Worktree {
    /// The checkout `claim` may work in, if any.
    #[cfg(unix)]
    pub(in crate::mira) async fn for_run(
        pool: &PgPool,
        claim: &Claim,
        p: &RunPrincipal,
    ) -> Result<Option<Arc<Self>>, Error> {
        use crate::mira::automations::controls::main_binding;
        use std::os::unix::fs::FileTypeExt;
        if !p.manual_activity() || !matches!(claim.kind.as_str(), "chat" | "task") {
            return Ok(None);
        }
        // A delegated run joins the asking run's checkout only when its agents may edit
        // code, and a turn an assignment's answer started opens none.
        if !p.may_edit_code() {
            return Ok(None);
        }
        let Some(hash) = main_binding::hash(&claim.owner)? else {
            return Ok(None);
        };
        let mut db = pool.acquire().await?;
        if main_binding::permission(&mut db, &claim.owner, &hash)
            .await?
            .is_none()
        {
            return Ok(None);
        }
        drop(db);
        match std::fs::symlink_metadata(homelab_workspace::broker::BROKER) {
            Ok(meta) if meta.file_type().is_socket() => {}
            Ok(_) => return Err(unavailable()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(broker_error(e)),
        }
        Ok(Some(Arc::new(Self {
            run: claim.id,
            lease: tokio::sync::Mutex::new(homelab_workspace::broker::Lease::new(
                claim.id,
                claim.token,
            )),
        })))
    }
    #[cfg(not(unix))]
    pub(in crate::mira) async fn for_run(
        _: &PgPool,
        _: &Claim,
        _: &RunPrincipal,
    ) -> Result<Option<Arc<Self>>, Error> {
        Ok(None)
    }

    #[cfg(unix)]
    async fn prepare(&self) -> Result<Value, Error> {
        let mut lease = self.lease.lock().await;
        let commit = lease.prepare().await.map_err(broker_error)?;
        Ok(serde_json::json!({ "commit": commit }))
    }
    #[cfg(not(unix))]
    async fn prepare(&self) -> Result<Value, Error> {
        Err(unavailable())
    }

    #[cfg(unix)]
    async fn snapshot(&self, commit: &str) -> Result<(Vec<u8>, Vec<String>), Error> {
        let result = self
            .lease
            .lock()
            .await
            .snapshot(commit)
            .await
            .map_err(broker_error)?;
        Ok((result.document.to_vec(), result.paths))
    }
    #[cfg(not(unix))]
    async fn snapshot(&self, _: &str) -> Result<(Vec<u8>, Vec<String>), Error> {
        Err(unavailable())
    }

    #[cfg(unix)]
    async fn tool(&self, request: &tool::Request) -> Result<Value, Error> {
        let bytes = self
            .lease
            .lock()
            .await
            .tool(request)
            .await
            .map_err(broker_error)?;
        let result: Value = serde_json::from_slice(&bytes).map_err(|_| unavailable())?;
        match result["error"].as_str() {
            Some(error) => Err(Error::bad(&error.chars().take(4000).collect::<String>())),
            None => Ok(result),
        }
    }
    #[cfg(not(unix))]
    async fn tool(&self, _: &tool::Request) -> Result<Value, Error> {
        Err(unavailable())
    }

    #[cfg(unix)]
    pub(in crate::mira) async fn release(&self) -> Result<(), Error> {
        self.lease
            .lock()
            .await
            .release()
            .await
            .map_err(broker_error)
    }
    #[cfg(not(unix))]
    pub(in crate::mira) async fn release(&self) -> Result<(), Error> {
        Ok(())
    }
}
pub(in crate::mira) async fn open(
    p: &RunPrincipal,
    input: Value,
) -> Result<Value, Error> {
    let _: Open = serde_json::from_value(input)?;
    let route = CURRENT
        .try_with(Clone::clone)
        .ok()
        .flatten()
        .filter(|w| w.run == p.id())
        .ok_or_else(unavailable)?;
    route.prepare().await
}
pub(in crate::mira) async fn capture(
    p: &RunPrincipal,
    input: &Value,
) -> Result<(Vec<u8>, Vec<String>, String), Error> {
    let q = Capture::deserialize(input)?;
    if !homelab_workspace::commit_id(&q.commit) {
        return Err(Error::bad("Choose the full base commit."));
    }
    let route = CURRENT
        .try_with(Clone::clone)
        .ok()
        .flatten()
        .filter(|w| w.run == p.id())
        .ok_or_else(unavailable)?;
    let (bytes, paths) = route.snapshot(&q.commit).await?;
    Ok((bytes, paths, q.commit))
}

/// Run one of Mira's workspace tools in the run's open checkout.
pub(in crate::mira) async fn call(
    p: &RunPrincipal,
    operation: &str,
    input: Value,
) -> Result<Value, Error> {
    let request = match operation {
        "mira_checkout_exec" => tool::Request::Exec(serde_json::from_value(input)?),
        "mira_checkout_read" => tool::Request::Read(serde_json::from_value(input)?),
        "mira_checkout_write" => tool::Request::Write(serde_json::from_value(input)?),
        "mira_checkout_edit" => tool::Request::Edit(serde_json::from_value(input)?),
        "mira_checkout_search" => tool::Request::Search(serde_json::from_value(input)?),
        _ => return Err(unavailable()),
    };
    let route = CURRENT
        .try_with(Clone::clone)
        .ok()
        .flatten()
        .filter(|w| w.run == p.id())
        .ok_or_else(unavailable)?;
    route.tool(&request).await
}
