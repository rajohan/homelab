//! Only replace a displaced Monitor receiver. A stopped receiver stays stopped.
use super::{Location, SYSTEMCTL, fields, idle};
use crate::files;
use homelab_versions::targets::UNIFI_RECEIVER;
use std::{fs, path::Path};

const UNIT: &str = "/etc/systemd/system/homelab-unifi-threats.service";
pub(crate) const UNIFI_LISTENER: &str = "10.77.20.3:5514";
const DEFINITION: &[u8] = include_bytes!(
    "../../files/monitor/etc/systemd/system/homelab-unifi-threats.service"
);
const TOOL: &str = "/usr/local/libexec/homelab-host";
const UNKNOWN: &str = "usage-unknown";

pub(super) async fn verify(
    expected: Option<&str>,
    before: bool,
) -> Result<(), &'static str> {
    let unit = Path::new(UNIT);
    files::trusted_ancestors(unit).map_err(|_| UNKNOWN)?;
    if files::read(unit, DEFINITION.len()).map_err(|_| UNKNOWN)? != DEFINITION
        || std::env::current_exe().map_err(|_| UNKNOWN)? != Path::new(TOOL)
    {
        return Err(UNKNOWN);
    }
    let status = Location::Local.run(&[SYSTEMCTL, "show", "--all", "-p",
        "ActiveState,SubState,MainPID,InvocationID,FragmentPath,DropInPaths,NeedDaemonReload",
        "--", UNIFI_RECEIVER], 5).await.map_err(|_| UNKNOWN)?;
    let (pid, instance) = idle::listener(&status)?;
    let service = fields(&status);
    if Some(instance) != expected
        || service.get("SubState") != Some(&"running")
        || service.get("FragmentPath") != Some(&UNIT)
        || service.get("DropInPaths") != Some(&"")
        || service.get("NeedDaemonReload") != Some(&"no")
    {
        return Err(UNKNOWN);
    }
    let exe = format!("/proc/{pid}/exe");
    let target = fs::read_link(&exe).map_err(|_| UNKNOWN)?;
    if before {
        if target != Path::new(&format!("{TOOL} (deleted)")) {
            return Err(UNKNOWN);
        }
    } else {
        if target != Path::new(TOOL) {
            return Err(UNKNOWN);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let actual = fs::metadata(&exe).map_err(|_| UNKNOWN)?;
            let installed = fs::metadata("/proc/self/exe").map_err(|_| UNKNOWN)?;
            if (actual.dev(), actual.ino()) != (installed.dev(), installed.ino()) {
                return Err(UNKNOWN);
            }
        }
    }
    let sockets = Location::Local
        .run(&["/usr/bin/ss", "-Huanp", "sport = :5514"], 5)
        .await
        .map_err(|_| UNKNOWN)?;
    socket(&sockets, pid, before)
}

fn socket(output: &str, pid: u32, before: bool) -> Result<(), &'static str> {
    let columns: Vec<_> = output.split_whitespace().collect();
    let ["UNCONN", queued, "0", UNIFI_LISTENER, "0.0.0.0:*", owner] = columns.as_slice()
    else {
        return Err(UNKNOWN);
    };
    let prefix = format!("users:((\"homelab-host\",pid={pid},fd=");
    if owner
        .strip_prefix(&prefix)
        .and_then(|s| s.strip_suffix("))"))
        .and_then(|s| s.parse::<u32>().ok())
        .is_none()
    {
        return Err(UNKNOWN);
    }
    if queued.parse::<u64>().map_err(|_| UNKNOWN)? != 0 && before {
        return Err("receiver-busy");
    }
    Ok(())
}
