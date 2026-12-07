use super::{Entry, Rollout, table};
use crate::{Result, command, software};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

const PREVIOUS: &str = "/var/backups/homelab-host-files";

fn host() -> Result<String> {
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    Ok(name.trim().split('.').next().unwrap_or_default().to_owned())
}

fn group(name: &str) -> Result<u32> {
    if name == "root" {
        return Ok(0);
    }
    fs::read_to_string("/etc/group")?
        .lines()
        .find_map(|line| {
            let mut fields = line.split(':');
            (fields.next() == Some(name))
                .then(|| fields.nth(1)?.parse().ok())
                .flatten()
        })
        .ok_or_else(|| "host_file_group_missing".into())
}

fn matches(entry: &Entry) -> Result<bool> {
    match fs::symlink_metadata(entry.path) {
        Ok(found) if found.is_file() => Ok(found.permissions().mode() & 0o7777
            == entry.mode
            && found.uid() == 0
            && found.gid() == group(entry.group)?
            && fs::read(entry.path)? == entry.body),
        Ok(_) => Err("host_file_not_regular".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Writes the content beside its destination, with the destination's extension so a
/// validator that goes by file name accepts it.
fn stage(
    path: &Path,
    body: &[u8],
    mode: u32,
    gid: u32,
    create: bool,
) -> Result<NamedTempFile> {
    let parent = path.parent().ok_or("host_file_path")?;
    if create {
        fs::create_dir_all(parent)?;
    }
    let suffix = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let mut temp = tempfile::Builder::new()
        .prefix(".host-file-")
        .suffix(&suffix)
        .tempfile_in(parent)?;
    temp.write_all(body)?;
    std::os::unix::fs::fchown(temp.as_file(), Some(0), Some(gid))?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn persist(temp: NamedTempFile, path: &Path) -> Result<()> {
    temp.persist(path)?;
    fs::File::open(path.parent().ok_or("host_file_path")?)?.sync_all()?;
    Ok(())
}

async fn accepted(check: &[&str], staged: &Path) -> Result<bool> {
    let Some((program, args)) = check.split_first() else {
        return Ok(true);
    };
    let staged = staged.to_str().ok_or("host_file_path")?;
    let args = args.iter().map(|arg| arg.replace("{}", staged));
    let (status, _) =
        command::capture_with_timeout(program, args, true, Duration::from_secs(120))
            .await?;
    Ok(status.success())
}

/// Reports the files that differ from this release, and with `apply` replaces them.
/// Guarded files are only reported.
pub(super) async fn sync(apply: bool) -> Result<Value> {
    let host = host()?;
    // Compare everything first, so an unexpected path stops the run before any file is written.
    let mut stale = Vec::new();
    let mut guarded = Vec::new();
    for entry in table::FILES
        .iter()
        .filter(|e| e.hosts.contains(&host.as_str()))
    {
        if matches(entry)? {
            continue;
        }
        match entry.rollout {
            Rollout::Guarded { .. } => guarded.push(entry.path),
            _ => stale.push(entry),
        }
    }
    let changed = stale.iter().map(|e| e.path).collect::<Vec<_>>();
    let mut units = Vec::new();
    if apply {
        // Stage and validate every file before the first one is replaced.
        let mut staged = Vec::new();
        for entry in &stale {
            let temp = stage(
                Path::new(entry.path),
                entry.body,
                entry.mode,
                group(entry.group)?,
                true,
            )?;
            if let Rollout::Checked { check, unit } = entry.rollout {
                if !accepted(check, temp.path()).await? {
                    return Err(format!("host_file_rejected: {}", entry.path).into());
                }
                if !units.contains(&unit) {
                    units.push(unit);
                }
            }
            staged.push((temp, entry.path));
        }
        for (temp, path) in staged {
            persist(temp, Path::new(path))?;
        }
    }
    let mut removed = Vec::new();
    for (path, hosts) in table::RETIRED {
        if !hosts.contains(&host.as_str()) || !Path::new(path).try_exists()? {
            continue;
        }
        if apply {
            fs::remove_file(path)?;
            // A drop-in directory goes too once it is empty.
            if let Some(parent) = Path::new(path).parent()
                && parent.extension().is_some_and(|e| e == "d")
            {
                let _ = fs::remove_dir(parent);
            }
        }
        removed.push(*path);
    }
    if apply
        && changed
            .iter()
            .chain(&removed)
            .any(|path| path.starts_with("/etc/systemd/system/"))
    {
        software::run("/usr/bin/systemctl", &["daemon-reload"], 120).await?;
    }
    // A unit that is not running is left alone and reads the new file when it starts.
    let mut failed = Vec::new();
    for &unit in &units {
        if software::run("/usr/bin/systemctl", &["try-reload-or-restart", unit], 300)
            .await
            .is_err()
        {
            failed.push(unit);
        }
    }
    if !failed.is_empty() {
        return Err(format!("host_file_unit_failed: {}", failed.join(" ")).into());
    }
    Ok(
        json!({"host":host,"applied":apply,"changed":changed,"removed":removed,"guarded":guarded,"reloaded":units}),
    )
}

fn guarded_entry(path: &str) -> Result<(&'static Entry, &'static [&'static str])> {
    let host = host()?;
    table::FILES
        .iter()
        .find_map(|entry| match entry.rollout {
            Rollout::Guarded { check }
                if entry.path == path && entry.hosts.contains(&host.as_str()) =>
            {
                Some((entry, check))
            }
            _ => None,
        })
        .ok_or_else(|| "host_file_not_guarded".into())
}

fn previous(path: &str) -> PathBuf {
    Path::new(PREVIOUS).join(path.trim_start_matches('/').replace('/', "__"))
}

/// Replaces one guarded file and keeps what was there. Nothing is reloaded: the operator
/// decides when the service reads the new file.
pub(super) async fn guarded(path: &str) -> Result<Value> {
    let (entry, check) = guarded_entry(path)?;
    if matches(entry)? {
        return Ok(json!({"path":path,"changed":false}));
    }
    let target = Path::new(entry.path);
    // A rebuilt host may not have the directory yet.
    let temp = stage(target, entry.body, entry.mode, group(entry.group)?, true)?;
    if !accepted(check, temp.path()).await? {
        return Err(format!("host_file_rejected: {path}").into());
    }
    let kept = target.try_exists()?;
    if kept {
        fs::create_dir_all(PREVIOUS)?;
        fs::set_permissions(PREVIOUS, fs::Permissions::from_mode(0o700))?;
        let found = fs::symlink_metadata(target)?;
        let copy = stage(
            &previous(path),
            &fs::read(target)?,
            found.permissions().mode() & 0o7777,
            found.gid(),
            false,
        )?;
        persist(copy, &previous(path))?;
    }
    persist(temp, target)?;
    Ok(json!({"path":path,"changed":true,"previousKept":kept}))
}

/// Puts back the content a guarded file had before it was last applied.
pub(super) fn restore(path: &str) -> Result<Value> {
    let (entry, _) = guarded_entry(path)?;
    let kept = previous(path);
    let found = fs::symlink_metadata(&kept)?;
    if !found.is_file() || found.uid() != 0 {
        return Err("host_file_previous_invalid".into());
    }
    let temp = stage(
        Path::new(entry.path),
        &fs::read(&kept)?,
        found.permissions().mode() & 0o7777,
        found.gid(),
        false,
    )?;
    persist(temp, Path::new(entry.path))?;
    Ok(json!({"path":path,"restored":true}))
}
