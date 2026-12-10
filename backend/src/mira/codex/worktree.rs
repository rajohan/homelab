//! Codex's native route to the run's Main checkout, through Codex's exec server in the
//! guest, while Codex works there with its own tools.
use super::{Connection, threads::Spec};
use crate::{Error, mira::runtime::workspace::Worktree};

fn unavailable() -> Error {
    Error::precondition("This run has no available Main workspace.")
}

impl Worktree {
    #[cfg(unix)]
    async fn register(&self, rpc: &mut Connection) -> Result<(), Error> {
        let route = self.route().ok_or_else(unavailable)?;
        rpc.request("environment/add", route.registration(self.chat()))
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
        self.activated();
        Ok(thread)
    }
}
