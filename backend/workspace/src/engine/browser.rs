//! Container definition for a browser session on its reserved local Engine.
use super::{ContainerKind, Creation, Engine, Network, Slot, invalid};
use serde_json::{Value, json};
use std::io;
use uuid::Uuid;

impl Slot {
    pub fn mode(&self) -> Option<&'static str> {
        match self.network {
            Some(Network::Connected) => Some("connected"),
            Some(Network::Internet) => Some("internet"),
            None => None,
        }
    }
}
/// The moby/profiles release the vendored seccomp profile comes from (tag `seccomp/v…`).
/// The dependency check compares it with upstream's releases.
pub const SECCOMP_VERSION: &str = "0.3.0";

/// Docker's default seccomp profile, `seccomp/default.json` from moby/profiles at
/// `SECCOMP_VERSION`, with only its whitespace changed by the repository formatter. It is
/// Apache-2.0 licensed; the license is `docker-default-seccomp.LICENSE` beside it. To follow
/// upstream, replace the file, format it and raise `SECCOMP_VERSION`.
const DEFAULT_SECCOMP: &str = include_str!("docker-default-seccomp.json");

/// The seccomp profile for a browser container: Docker's default plus the three system calls
/// Chromium's own sandbox needs to put each renderer in fresh user, PID and network
/// namespaces and an empty root. The default profile allows them only to a container that
/// holds `CAP_SYS_ADMIN` or `CAP_SYS_CHROOT`; this container holds no capability, and the
/// sandbox gets them inside the user namespace it creates instead. `clone3` stays refused
/// with `ENOSYS`, as in the default, so the C library falls back to `clone`.
fn seccomp() -> io::Result<String> {
    let mut profile: Value =
        serde_json::from_str(DEFAULT_SECCOMP).map_err(|_| invalid())?;
    profile["syscalls"]
        .as_array_mut()
        .ok_or_else(invalid)?
        .push(json!({
            "names":["clone","unshare","chroot"],
            "action":"SCMP_ACT_ALLOW",
            "comment":"Chromium's namespace sandbox"
        }));
    Ok(format!("seccomp={profile}"))
}

impl Engine {
    /// The caller commits creation intent before this call and records the returned immutable ID before attaching.
    pub async fn create_browser(
        &self,
        owner: Uuid,
        image: &str,
        slot: Option<&Slot>,
        saved: bool,
    ) -> io::Result<Creation> {
        if !image.strip_prefix("sha256:").is_some_and(crate::valid_hash) {
            return Err(invalid());
        }
        let kind = ContainerKind::Browser;
        let name = format!("{}-{owner}", kind.prefix());
        let mut env = vec!["HOME=/home/mira".to_owned()];
        let mut host = json!({
            "AutoRemove":true, "Init":true, "NetworkMode":"none", "ReadonlyRootfs":true,
            "CapDrop":["ALL"], "SecurityOpt":["no-new-privileges:true", seccomp()?],
            "Memory":1536_u64*1024*1024, "NanoCpus":2_000_000_000_u64, "PidsLimit":256,
            "Tmpfs":{
                "/tmp":"rw,nosuid,nodev,size=256m",
                "/home/mira":"rw,nosuid,nodev,size=128m,uid=1000,gid=1000"
            },
            "LogConfig":{"Type":"none","Config":{}}, "RestartPolicy":{"Name":"no","MaximumRetryCount":0},
            "Binds":[], "PortBindings":{}
        });
        if let Some(slot) = slot {
            let egress = slot.egress();
            self.verify_slot(&egress, None, slot.mode()).await?;
            host["NetworkMode"] = Value::String(egress.network_id);
            host["Dns"] = json!(["127.0.0.1"]);
            host["Tmpfs"]["/etc/chromium/policies/managed"] =
                json!("rw,nosuid,nodev,noexec,size=64k,uid=1000,gid=1000");
            env.push(format!(
                "MIRA_BROWSER_NETWORK={}",
                slot.mode().unwrap_or("public")
            ));
        }
        if saved {
            env.push("MIRA_BROWSER_PROFILE=saved".into());
            host["Tmpfs"]["/var/lib/mira-browser-profile"] =
                json!("rw,nosuid,nodev,noexec,size=64m,uid=1000,gid=1000,mode=0700");
        }
        let spec = json!({
            "Image":image, "User":"1000:1000", "Entrypoint":["/usr/local/bin/mira-browser"], "Cmd":[],
            "Labels":{(kind.label()):owner}, "OpenStdin":true,"StdinOnce":true,"Tty":false,
            "AttachStdin":true,"AttachStdout":true,"AttachStderr":false,
            "NetworkDisabled":slot.is_none(), "Env":env,"HostConfig":host
        });
        self.create(&name, spec).await
    }
}
