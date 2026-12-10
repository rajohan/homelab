//! Run-scoped access to the private Main checkout. Model input never chooses a broker endpoint.
use super::{Connection, threads::Spec};
use crate::{
    Error,
    mira::{Operation, authority::RunPrincipal, executor::leases::Claim},
};
use serde::Deserialize;
use serde_json::Value;
use sqlx::PgPool;
use std::{
    sync::Arc,
    sync::atomic::{AtomicBool, Ordering},
};
use uuid::Uuid;

pub(super) const ROOT: &str = "/workspace/repo";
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
        "Open the isolated Main checkout for Git, terminal and file edits. Source tasks start on current main with saved edits for that base. The checkout is then offline. Use the package and skill tools for upstream data, and the Main code check for dependency installation and verification. Use the returned commit for snapshots and skill plans. If requiresNextTurn is true, finish this turn briefly. This run continues automatically.",
    ),
    Operation::operator::<Capture>(
        "mira_code_workspace_snapshot",
        "Capture the checkout's edits against an exact base commit. Returns the immutable editsId and affected paths for checks and publication.",
    ),
];

tokio::task_local! { pub(super) static CURRENT: Option<Arc<Worktree>>; }

pub(in crate::mira) struct Worktree {
    run: Uuid,
    chat: Uuid,
    requested: AtomicBool,
    active: AtomicBool,
    #[cfg(unix)]
    route: homelab_workspace::bridge::Route,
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
impl Worktree {
    #[cfg(unix)]
    pub(super) async fn for_run(
        pool: &PgPool,
        claim: &Claim,
        p: &RunPrincipal,
    ) -> Result<Option<Arc<Self>>, Error> {
        use crate::mira::automations::controls::main_binding;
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
        let route =
            match homelab_workspace::bridge::Route::open(claim.id, claim.token).await {
                Ok(route) => route,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
                Err(e) => return Err(broker_error(e)),
            };
        Ok(Some(Arc::new(Self {
            run: claim.id,
            chat: claim.chat,
            requested: false.into(),
            active: false.into(),
            route,
            lease: tokio::sync::Mutex::new(homelab_workspace::broker::Lease::new(
                claim.id,
                claim.token,
            )),
        })))
    }
    #[cfg(not(unix))]
    pub(super) async fn for_run(
        _: &PgPool,
        _: &Claim,
        _: &RunPrincipal,
    ) -> Result<Option<Arc<Self>>, Error> {
        Ok(None)
    }

    pub(super) fn active(&self) -> bool {
        self.active.load(Ordering::Acquire)
    }
    pub(in crate::mira) fn confirm_open(run: Uuid) {
        CURRENT.with(|worktree| {
            if let Some(w) = worktree.as_ref().filter(|w| w.run == run) {
                w.requested.store(true, Ordering::Release);
            }
        });
    }
    pub(super) fn requested(&self) -> bool {
        self.requested.load(Ordering::Acquire)
    }
    pub(super) fn id(&self) -> String {
        format!("main-{}", self.chat)
    }

    #[cfg(unix)]
    async fn prepare(&self) -> Result<Value, Error> {
        let mut lease = self.lease.lock().await;
        let commit = lease.prepare().await.map_err(broker_error)?;
        Ok(serde_json::json!({"commit":commit,"requiresNextTurn":!self.active()}))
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
    pub(super) async fn release(&self) -> Result<(), Error> {
        self.lease
            .lock()
            .await
            .release()
            .await
            .map_err(broker_error)
    }
    #[cfg(not(unix))]
    pub(super) async fn release(&self) -> Result<(), Error> {
        Ok(())
    }

    #[cfg(unix)]
    async fn register(&self, rpc: &mut Connection) -> Result<(), Error> {
        rpc.request("environment/add", self.route.registration(self.chat))
            .await?;
        let params = serde_json::json!({"environmentId":self.id()});
        let info = rpc.request("environment/info", params.clone()).await?;
        if info["cwd"] != "file:///workspace/repo"
            || info["shell"]["name"] != "bash"
            || rpc.request("environment/status", params).await?["status"] != "ready"
        {
            return Err(unavailable());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    async fn register(&self, _: &mut Connection) -> Result<(), Error> {
        Err(unavailable())
    }

    pub(super) async fn activate(
        &self,
        rpc: &mut Connection,
        spec: &Spec<'_>,
        thread: &str,
        ephemeral: bool,
    ) -> Result<String, Error> {
        self.register(rpc).await?;
        let id = self.id();
        let thread = spec.activate(rpc, thread, &id, ephemeral).await?;
        self.active.store(true, Ordering::Release);
        Ok(thread)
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
        .filter(|w| w.run == p.id() && w.active())
        .ok_or_else(unavailable)?;
    let (bytes, paths) = route.snapshot(&q.commit).await?;
    Ok((bytes, paths, q.commit))
}
