//! The Main broker owns a few disposable checkouts per host, one for each operator run that
//! opened one. A checkout never regains network access. A public command gets a separate empty guest.
use super::*;
use crate::{commit_id, retained, valid_hash};
use tokio::io::{AsyncRead, AsyncWrite};

pub struct Guest {
    engine: Engine,
    host: Uuid,
    run: Uuid,
    image: String,
    id: String,
    // This open descriptor owns container stdin; the guest exits when it is dropped.
    _lifetime: std::sync::Mutex<Duplex>,
}
fn name(host: Uuid, run: Uuid) -> String {
    format!("mira-workspace-{host}-{run}")
}
/// The container's ID, if it is a workspace of `host`, and of `run` when one is given.
fn ownership(row: &Value, host: Uuid, run: Option<Uuid>) -> io::Result<&str> {
    let labels = &row["Config"]["Labels"];
    let id = labels["io.homelab.mira.workspace-run"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .filter(|id| run.is_none_or(|r| r == *id))
        .ok_or_else(invalid)?;
    if row["Name"] != format!("/{}", name(host, id))
        || labels["io.homelab.mira.workspace-host"] != host.to_string()
    {
        return Err(invalid());
    }
    row["Id"]
        .as_str()
        .filter(|v| valid_hash(v))
        .ok_or_else(invalid)
}
impl Engine {
    /// Remove what is left of `run`'s workspace. Call only while the broker serves no
    /// workspace for `run`; remove the observed immutable ID.
    pub async fn recover_workspace(&self, host: Uuid, run: Uuid) -> io::Result<()> {
        let (status, row) = self
            .json(
                Method::GET,
                &format!("/containers/{}/json", name(host, run)),
                None,
            )
            .await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(());
        }
        if status != StatusCode::OK {
            return Err(invalid());
        }
        self.remove_workspace(ownership(&row, host, Some(run))?, host, Some(run), None)
            .await
    }
    /// Remove every workspace container of `host`. Call only before the broker serves any.
    pub async fn recover_workspaces(&self, host: Uuid) -> io::Result<()> {
        // {"label":["io.homelab.mira.workspace-host=<host>"]}, URL-encoded.
        let filter = format!(
            "%7B%22label%22%3A%5B%22io.homelab.mira.workspace-host%3D{host}%22%5D%7D"
        );
        let rows = self
            .get(&format!("/containers/json?all=1&filters={filter}"))
            .await?;
        for row in rows.as_array().ok_or_else(invalid)? {
            let id = row["Id"]
                .as_str()
                .filter(|s| valid_hash(s))
                .ok_or_else(invalid)?;
            self.remove_workspace(id, host, None, None).await?;
        }
        Ok(())
    }
    async fn remove_workspace(
        &self,
        id: &str,
        host: Uuid,
        run: Option<Uuid>,
        image: Option<&str>,
    ) -> io::Result<()> {
        self.remove_owned(id, || async {
            let (status, row) = self
                .json(Method::GET, &format!("/containers/{id}/json"), None)
                .await?;
            if status == StatusCode::NOT_FOUND {
                return Ok(false);
            }
            if status != StatusCode::OK
                || ownership(&row, host, run)? != id
                || image.is_some_and(|expected| row["Image"] != expected)
            {
                return Err(invalid());
            }
            Ok(true)
        })
        .await
    }
    pub async fn open_workspace(
        &self,
        host: Uuid,
        run: Uuid,
        image: &str,
        slot: &Egress,
        revision: &str,
    ) -> io::Result<(Guest, String)> {
        if !(revision == "refs/heads/main" || commit_id(revision)) {
            return Err(invalid());
        }
        let guest = self.new_guest(host, run, image, slot).await?;
        let start = async {
            let mut result = Vec::new();
            guest
                .run_guest(
                    &["/opt/homelab/workspace", "bootstrap", revision],
                    true,
                    None,
                    &mut result,
                    128,
                )
                .await?;
            let commit = std::str::from_utf8(&result).map_err(|_| invalid())?.trim();
            if !commit_id(commit) || (revision != "refs/heads/main" && revision != commit)
            {
                return Err(invalid());
            }
            if self
                .json(
                    Method::POST,
                    &format!("/networks/{}/disconnect", slot.network_id),
                    Some(json!({"Container":guest.id,"Force":false})),
                )
                .await?
                .0
                != StatusCode::OK
            {
                return Err(invalid());
            }
            guest.offline().await?;
            Ok(commit.to_owned())
        }
        .await;
        match start {
            Ok(commit) => Ok((guest, commit)),
            Err(error) => {
                guest.close().await?;
                Err(error)
            }
        }
    }

    /// Run in a throwaway guest with the public proxy. Its filesystem starts
    /// empty and is never restored, checkpointed or shared with an offline guest.
    pub async fn public_command(
        &self,
        host: Uuid,
        receipt: Uuid,
        image: &str,
        slot: &Egress,
        command: &str,
    ) -> io::Result<Vec<u8>> {
        use crate::tool;
        use tokio::io::AsyncWriteExt;
        if command.trim().is_empty() || command.len() > 8192 || command.contains('\0') {
            return Err(invalid());
        }
        let guest = self.new_guest(host, receipt, image, slot).await?;
        let answer = async {
            let argv = ["/bin/sh", "-c", "mkdir /workspace/repo && cd /workspace/repo && exec /opt/homelab/workspace tool"];
            let (id,stream)=guest.start_exec(&argv,true,true).await?;
            let (mut src,mut dst)=tokio::io::split(stream);
            let mut data=serde_json::to_vec(&tool::Request::Exec(tool::Exec{
                command: command.into(), cwd: None, timeout_seconds:Some(90),
            })).map_err(io::Error::other)?;
            data.push(b'\n');
            dst.write_all(&data).await?;
            let mut reply=Vec::new();
            stdout::copy(&mut src,&mut reply,stdout::Limit::Total(tool::REPLY_BYTES)).await?;
            if !guest.succeeded(&id,5).await? {return Err(invalid());}
            // The command can interfere with its own helper. Accept only tool
            // output and never interpret a result as a check or an approval.
            let result: tool::Ran = serde_json::from_slice(&reply).map_err(|_| invalid())?;
            serde_json::to_vec(&result).map_err(io::Error::other)
        }.await;
        guest.close().await?;
        answer
    }

    async fn new_guest(
        &self,
        host: Uuid,
        run: Uuid,
        image: &str,
        slot: &Egress,
    ) -> io::Result<Guest> {
        if !slot.valid() || !image.strip_prefix("sha256:").is_some_and(valid_hash) {
            return Err(invalid());
        }
        self.verify_slot(slot, None, None).await?;
        let mut config = Self::isolated_config(slot, 4, 8);
        config["AutoRemove"] = json!(true);
        config["Tmpfs"]["/workspace"] =
            json!("rw,nosuid,nodev,exec,size=4g,mode=0700,uid=1000,gid=1000");
        let spec = json!({"Image":image,"User":"1000:1000","WorkingDir":"/tmp","Entrypoint":["/usr/bin/timeout"],"Cmd":["--signal=KILL","7200s","/opt/homelab/workspace","wait"],"Labels":{"io.homelab.mira.workspace-host":host,"io.homelab.mira.workspace-run":run},"OpenStdin":true,"StdinOnce":true,"Tty":false,"AttachStdin":true,"AttachStdout":false,"AttachStderr":false,"NetworkDisabled":false,"Env":["HOME=/tmp","TMPDIR=/tmp","CARGO_HOME=/tmp/.cargo","GIT_CONFIG_NOSYSTEM=1","GIT_CONFIG_GLOBAL=/dev/null","GIT_TERMINAL_PROMPT=0","CI=true"],"HostConfig":config});
        let (status, body) = self
            .json(
                Method::POST,
                &format!("/containers/create?name={}", name(host, run)),
                Some(spec),
            )
            .await?;
        if status != StatusCode::CREATED {
            return Err(invalid());
        }
        let id = body["Id"]
            .as_str()
            .filter(|s| valid_hash(s))
            .ok_or_else(invalid)?;
        let start = async {
            let row = self.get(&format!("/containers/{id}/json")).await?;
            if ownership(&row, host, Some(run))? != id || row["Image"] != image {
                return Err(invalid());
            }
            let lifetime = self
                .attached(
                    &format!(
                        "/containers/{id}/attach?stream=1&stdin=1&stdout=0&stderr=0"
                    ),
                    None,
                )
                .await?;
            if self
                .json(Method::POST, &format!("/containers/{id}/start"), None)
                .await?
                .0
                != StatusCode::NO_CONTENT
            {
                return Err(invalid());
            }
            let guest = Guest {
                engine: self.clone(),
                host,
                run,
                image: image.to_owned(),
                id: id.to_owned(),
                _lifetime: std::sync::Mutex::new(lifetime),
            };
            self.verify_slot(slot, Some(id), None).await?;
            Ok(guest)
        }
        .await;
        if start.is_err() {
            self.remove_workspace(id, host, Some(run), Some(image))
                .await?;
        }
        start
    }
}
impl Guest {
    pub async fn offline(&self) -> io::Result<()> {
        let row = self
            .engine
            .get(&format!("/containers/{}/json", self.id))
            .await?;
        if ownership(&row, self.host, Some(self.run))? != self.id
            || row["Image"] != self.image
            || row["State"]["Running"] != true
            || !row["NetworkSettings"]["Networks"]
                .as_object()
                .is_some_and(|n| n.is_empty())
        {
            return Err(invalid());
        }
        Ok(())
    }
    async fn start_exec(
        &self,
        argv: &[&str],
        bootstrap: bool,
        stdin: bool,
    ) -> io::Result<(String, Duplex)> {
        if !bootstrap {
            self.offline().await?;
        }
        let env = if bootstrap {
            vec![
                "https_proxy=http://mira-egress:3128",
                "http_proxy=http://mira-egress:3128",
                "HTTPS_PROXY=http://mira-egress:3128",
                "HTTP_PROXY=http://mira-egress:3128",
            ]
        } else {
            vec![]
        };
        let spec = json!({"User":"1000:1000","WorkingDir":if bootstrap{"/tmp"}else{"/workspace/repo"},"Cmd":argv,"Env":env,"AttachStdout":true,"AttachStdin":stdin,"AttachStderr":false,"Tty":false,"Privileged":false});
        let (status, body) = self
            .engine
            .json(
                Method::POST,
                &format!("/containers/{}/exec", self.id),
                Some(spec),
            )
            .await?;
        if status != StatusCode::CREATED {
            return Err(invalid());
        }
        let id = body["Id"]
            .as_str()
            .filter(|s| valid_hash(s))
            .ok_or_else(invalid)?;
        let stream = self
            .engine
            .attached(
                &format!("/exec/{id}/start"),
                Some(json!({"Detach":false,"Tty":false})),
            )
            .await?;
        Ok((id.to_owned(), stream))
    }
    async fn run_guest<W: AsyncWrite + Unpin>(
        &self,
        cmd: &[&str],
        bootstrap: bool,
        input: Option<&mut (dyn AsyncRead + Unpin + Send)>,
        out: &mut W,
        max: usize,
    ) -> io::Result<()> {
        let (id, stream) = self.start_exec(cmd, bootstrap, input.is_some()).await?;
        let (mut src, mut dst) = tokio::io::split(stream);
        let write = async {
            if let Some(reader) = input {
                let mut bounded = reader.take(retained::LIMIT + 1);
                if tokio::io::copy(&mut bounded, &mut dst).await? > retained::LIMIT {
                    return Err(invalid());
                }
                dst.shutdown().await?;
            }
            Ok(())
        };
        tokio::try_join!(
            write,
            stdout::copy(&mut src, out, stdout::Limit::Total(max))
        )?;
        let status = self.engine.get(&format!("/exec/{id}/json")).await?;
        if status["Running"] != false
            || status["ExitCode"] != 0
            || status["ContainerID"] != self.id
        {
            return Err(invalid());
        }
        Ok(())
    }
    pub async fn restore(
        &self,
        src: &mut (dyn AsyncRead + Unpin + Send),
    ) -> io::Result<()> {
        self.run_guest(
            &["/opt/homelab/workspace", "restore"],
            false,
            Some(src),
            &mut tokio::io::sink(),
            0,
        )
        .await
    }
    pub async fn save<W: AsyncWrite + Unpin>(&self, out: &mut W) -> io::Result<()> {
        self.run_guest(
            &["/opt/homelab/workspace", "save"],
            false,
            None,
            out,
            retained::LIMIT as usize,
        )
        .await
    }
    pub async fn snapshot(&self, revision: &str) -> io::Result<Vec<u8>> {
        if !commit_id(revision) {
            return Err(invalid());
        }
        let mut data = Vec::new();
        self.run_guest(
            &["/opt/homelab/workspace", "snapshot", revision],
            false,
            None,
            &mut data,
            (1 << 20) + 1,
        )
        .await?;
        Ok(data)
    }
    /// Start one Mira workspace tool call, which reads its request from the stream and
    /// writes its result back. The exec's id tells how the call's helper ended.
    pub async fn tool(&self) -> io::Result<(String, Duplex)> {
        self.start_exec(&["/opt/homelab/workspace", "tool"], false, true)
            .await
    }
    /// Whether an exec in this guest ended with status 0, waiting up to `seconds` for it.
    pub async fn succeeded(&self, exec: &str, seconds: u64) -> io::Result<bool> {
        for _ in 0..seconds * 10 {
            let status = self.engine.get(&format!("/exec/{exec}/json")).await?;
            if status["ContainerID"] != self.id {
                return Err(invalid());
            }
            if status["Running"] == false {
                return Ok(status["ExitCode"] == 0);
            }
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        Ok(false)
    }
    /// End every process in the guest but the ones that hold it open, so nothing a
    /// command left behind runs on.
    pub async fn reap(&self) -> io::Result<()> {
        tokio::time::timeout(
            std::time::Duration::from_secs(20),
            self.run_guest(
                &["/opt/homelab/workspace", "reap"],
                false,
                None,
                &mut tokio::io::sink(),
                0,
            ),
        )
        .await
        .map_err(|_| invalid())?
    }
    pub async fn close(self) -> io::Result<()> {
        self.engine
            .remove_workspace(&self.id, self.host, Some(self.run), Some(&self.image))
            .await
    }
}
