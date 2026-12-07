//! The scripts and systemd units that belong to a host ship inside this binary,
//! so a host tool update also brings them up to date.
mod table;

use crate::{Result, software};
use serde_json::{Value, json};
use std::{fs, path::Path};

const STATE: &str = "/var/lib/homelab-host-files";
/// Retries `--apply` for as long as a run has left its marker in `STATE`.
const RETRY: &str = "homelab-host-files.timer";
/// The retry service and timer.
const RETRY_UNITS: &str = "/etc/systemd/system/homelab-host-files.";

#[cfg_attr(not(unix), expect(dead_code))]
pub(super) struct Entry {
    path: &'static str,
    mode: u32,
    hosts: &'static [&'static str],
    body: &'static [u8],
}

#[cfg(unix)]
fn matches(entry: &Entry) -> Result<bool> {
    use std::os::unix::fs::{MetadataExt, PermissionsExt};
    match fs::symlink_metadata(entry.path) {
        // Root services run these, so a file another account owns is rewritten.
        Ok(found) if found.is_file() => Ok(found.permissions().mode() & 0o7777
            == entry.mode
            && found.uid() == 0
            && found.gid() == 0
            && fs::read(entry.path)? == entry.body),
        Ok(_) => Err("host_file_not_regular".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

#[cfg(unix)]
fn write(entry: &Entry) -> Result<()> {
    use std::{io::Write, os::unix::fs::PermissionsExt};
    let path = Path::new(entry.path);
    let parent = path.parent().ok_or("host_file_path")?;
    fs::create_dir_all(parent)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".host-file-")
        .tempfile_in(parent)?;
    temp.write_all(entry.body)?;
    std::os::unix::fs::fchown(temp.as_file(), Some(0), Some(0))?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(entry.mode))?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(not(unix))]
fn matches(_: &Entry) -> Result<bool> {
    Err("host_files_require_linux".into())
}

#[cfg(not(unix))]
fn write(_: &Entry) -> Result<()> {
    Err("host_files_require_linux".into())
}

/// Reports the files that differ from this release, and with `apply` replaces them.
/// A running service keeps its old script until it next starts.
pub(crate) async fn sync(apply: bool) -> Result<Value> {
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    let host = name.trim().split('.').next().unwrap_or_default();
    // A host this release has no files for is a new or renamed one, not an up-to-date one.
    if !table::FILES.iter().any(|e| e.hosts.contains(&host)) {
        return Err("host_files_unknown_host".into());
    }
    let unfinished = Path::new(STATE).join("apply-pending");
    let _lock = if apply {
        fs::create_dir_all(STATE)?;
        // One run at a time, so a run that finishes cannot clear the marker of one still going.
        let lock = fs::File::open(STATE)?;
        lock.lock()?;
        // Stays until this run has succeeded, so the retry timer picks up a failed one.
        fs::write(&unfinished, b"")?;
        Some(lock)
    } else {
        None
    };
    // Compare everything first, so an unexpected path stops the run before any file is written.
    let mut stale = Vec::new();
    for entry in table::FILES.iter().filter(|e| e.hosts.contains(&host)) {
        if !matches(entry)? {
            stale.push(entry);
        }
    }
    let changed = stale.iter().map(|e| e.path).collect::<Vec<_>>();
    let mut removed = Vec::new();
    for (path, hosts) in table::RETIRED {
        if !hosts.contains(&host) {
            continue;
        }
        match fs::symlink_metadata(path) {
            // Only a file or link can be removed, and that is known before anything is written.
            Ok(found) if found.is_dir() => return Err("host_file_not_regular".into()),
            Ok(_) => removed.push(*path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    if apply {
        let marker = Path::new(STATE).join("daemon-reload");
        let reload = marker.try_exists()?
            || changed
                .iter()
                .chain(&removed)
                .any(|path| path.starts_with("/etc/systemd/system/"));
        if reload {
            // Recorded before any unit changes, so a run that fails or is interrupted
            // still reloads systemd the next time.
            fs::create_dir_all(STATE)?;
            fs::write(&marker, b"")?;
        }
        // The retry timer is written and enabled first, so a failure below is retried
        // even on a host that gets these units for the first time.
        let (retry, stale): (Vec<_>, Vec<_>) = stale
            .into_iter()
            .partition(|e| e.path.starts_with(RETRY_UNITS));
        for entry in &retry {
            write(entry)?;
        }
        if table::FILES
            .iter()
            .any(|e| e.hosts.contains(&host) && e.path.ends_with(RETRY))
        {
            if !retry.is_empty() {
                software::run("/usr/bin/systemctl", &["daemon-reload"], 120).await?;
            }
            software::run("/usr/bin/systemctl", &["enable", "--now", RETRY], 120).await?;
        }
        for entry in stale {
            write(entry)?;
        }
        for path in &removed {
            fs::remove_file(path)?;
            // A drop-in directory goes too once it is empty.
            if let Some(parent) = Path::new(path).parent()
                && parent.extension().is_some_and(|e| e == "d")
            {
                let _ = fs::remove_dir(parent);
            }
        }
        if reload {
            software::run("/usr/bin/systemctl", &["daemon-reload"], 120).await?;
            fs::remove_file(&marker)?;
        }
        fs::remove_file(&unfinished)?;
    }
    Ok(json!({"host":host,"applied":apply,"changed":changed,"removed":removed}))
}
