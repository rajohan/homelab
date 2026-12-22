//! Only local bootstrap starts recovery. A later host-files apply may finish
//! the same approved request if e.g. the SSH app was still starting.
use super::{remove, replace, rooted};
use crate::{
    Result, command, digest, ha,
    host_files::needs::{HA_SSH_ACCESS, SSH_ACCESS},
    ssh_access::recovery::Approval,
};
use serde_json::{Value, json};
use std::{
    fs::OpenOptions,
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt},
    path::Path,
    time::Duration,
};

fn private(path: &Path) -> Result<Option<Vec<u8>>> {
    rooted(path)?;
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    if !meta.is_file()
        || meta.uid() != 0
        || meta.gid() != 0
        || meta.mode() & 0o7777 != 0o600
        || meta.nlink() != 1
        || meta.len() > 1024
    {
        return Err("unsafe_ssh_recovery_input".into());
    }
    let mut data = Vec::new();
    file.take(1025).read_to_end(&mut data)?;
    if data.len() as u64 != meta.len() {
        return Err("ssh_recovery_input_changed".into());
    }
    Ok(Some(data))
}

async fn local(data: &[u8]) -> Result<()> {
    // Never open an operator-controlled home or key file as root.
    let program = command::prepared(
        "/usr/sbin/runuser",
        [
            "-u",
            "rajohan",
            "--",
            "/usr/local/libexec/homelab-host",
            "restore-terminal",
        ],
        false,
        None,
    )?;
    let (status, _, _) =
        command::capture_command(program, Some(data), Duration::from_secs(10)).await?;
    if !status.success() {
        return Err("ssh_recovery_not_confirmed".into());
    }
    Ok(())
}

pub(super) async fn restore(
    host: &str,
    rebuilding: bool,
    waiting: &mut Vec<Value>,
) -> Result<()> {
    for (input, target, marker) in [
        (
            SSH_ACCESS,
            host,
            "/var/lib/homelab-host-files/restore-terminal",
        ),
        (
            HA_SSH_ACCESS,
            "ha",
            "/var/lib/homelab-host-files/restore-terminal-ha",
        ),
    ] {
        if target == "ha" && host != "pve" {
            continue;
        }
        let marker = Path::new(marker);
        let pending = private(marker)?;
        if !rebuilding && pending.is_none() {
            continue;
        }
        let Some(data) = private(Path::new(input))? else {
            // No approval. A later file placement must not revive a cancelled request.
            if pending.is_some() {
                remove(marker)?;
            }
            continue;
        };
        let digest = digest::bytes_hash(&data);
        if !rebuilding && pending.as_deref() != Some(digest.as_bytes()) {
            remove(marker)?;
            return Err("ssh_recovery_approval_changed".into());
        }
        let approval = Approval::parse(&data, target)?;
        if rebuilding {
            replace(marker, digest.as_bytes())?;
        }
        let result = if target == "ha" {
            ha::restore_terminal(&approval).await
        } else {
            local(&data).await
        };
        if result.is_ok() {
            remove(marker)?;
        } else {
            waiting.push(json!({"path":input,"needs":"verified Terminal access on the approved host"}));
        }
    }
    Ok(())
}
