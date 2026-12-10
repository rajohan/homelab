//! The Main broker owns a few disposable checkouts per host, one for each operator run that
//! opened one. Only bootstrap has network access.
use super::*;
use crate::{commit_id, valid_hash};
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
/// Without a run, a container named for the host alone, from when a host kept one
/// workspace, counts too.
fn ownership(row: &Value, host: Uuid, run: Option<Uuid>) -> io::Result<&str> {
    let labels = &row["Config"]["Labels"];
    let id = labels["io.homelab.mira.workspace-run"]
        .as_str()
        .and_then(|s| Uuid::parse_str(s).ok())
        .filter(|id| run.is_none_or(|r| r == *id))
        .ok_or_else(invalid)?;
    let named = row["Name"] == format!("/{}", name(host, id))
        || (run.is_none() && row["Name"] == format!("/mira-workspace-{host}"));
    if !named || labels["io.homelab.mira.workspace-host"] != host.to_string() {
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
        self.remove_workspace(ownership(&row, host, Some(run))?)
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
            let (status, row) = self
                .json(Method::GET, &format!("/containers/{id}/json"), None)
                .await?;
            // A workspace that exited removes itself.
            if status == StatusCode::NOT_FOUND {
                continue;
            }
            if status != StatusCode::OK || ownership(&row, host, None)? != id {
                return Err(invalid());
            }
            self.remove_workspace(id).await?;
        }
        Ok(())
    }
    async fn remove_workspace(&self, id: &str) -> io::Result<()> {
        if !valid_hash(id) {
            return Err(invalid());
        }
        let (status, _) = self
            .json(
                Method::DELETE,
                &format!("/containers/{id}?force=1&v=1"),
                None,
            )
            .await?;
        if !matches!(status, StatusCode::NO_CONTENT | StatusCode::NOT_FOUND) {
            return Err(invalid());
        }
        Ok(())
    }
    pub async fn open_workspace(
        &self,
        host: Uuid,
        run: Uuid,
        image: &str,
        slot: &Egress,
        revision: &str,
    ) -> io::Result<(Guest, String)> {
        if !slot.valid()
            || !image.strip_prefix("sha256:").is_some_and(valid_hash)
            || !(revision == "refs/heads/main" || commit_id(revision))
        {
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
                    Some(json!({"Container":id,"Force":false})),
                )
                .await?
                .0
                != StatusCode::OK
            {
                return Err(invalid());
            }
            guest.offline().await?;
            Ok((guest, commit.to_owned()))
        }
        .await;
        if start.is_err() {
            let (status, row) = self
                .json(Method::GET, &format!("/containers/{id}/json"), None)
                .await?;
            if status != StatusCode::NOT_FOUND {
                if status != StatusCode::OK
                    || ownership(&row, host, Some(run))? != id
                    || row["Image"] != image
                {
                    return Err(invalid());
                }
                self.remove_workspace(id).await?;
            }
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
        max: u64,
    ) -> io::Result<()> {
        let (id, stream) = self.start_exec(cmd, bootstrap, input.is_some()).await?;
        let (mut src, mut dst) = tokio::io::split(stream);
        let write = async {
            if let Some(reader) = input {
                let mut bounded = reader.take((96 << 20) + 1);
                if tokio::io::copy(&mut bounded, &mut dst).await? > 96 << 20 {
                    return Err(invalid());
                }
                dst.shutdown().await?;
            }
            Ok(())
        };
        tokio::try_join!(write, stdout_to(&mut src, out, max))?;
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
            96 << 20,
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
        let (status, row) = self
            .engine
            .json(Method::GET, &format!("/containers/{}/json", self.id), None)
            .await?;
        if status == StatusCode::NOT_FOUND {
            return Ok(());
        }
        if status != StatusCode::OK
            || ownership(&row, self.host, Some(self.run))? != self.id
            || row["Image"] != self.image
        {
            return Err(invalid());
        }
        self.engine.remove_workspace(&self.id).await
    }
}
/// Docker multiplexes stdout as framed bytes. Preserve backpressure without buffering an archive.
pub async fn stdout_to<R: AsyncRead + Unpin, W: AsyncWrite + Unpin>(
    reader: &mut R,
    out: &mut W,
    max: u64,
) -> io::Result<()> {
    let mut total = 0u64;
    loop {
        let mut header = [0; 8];
        if reader.read(&mut header[..1]).await? == 0 {
            break;
        }
        reader.read_exact(&mut header[1..]).await?;
        let length =
            u32::from_be_bytes(header[4..8].try_into().expect("four-byte length")) as u64;
        total = total
            .checked_add(length)
            .filter(|n| *n <= max)
            .ok_or_else(invalid)?;
        if header[..4] != [1, 0, 0, 0]
            || tokio::io::copy(&mut (&mut *reader).take(length), out).await? != length
        {
            return Err(invalid());
        }
    }
    out.flush().await
}
