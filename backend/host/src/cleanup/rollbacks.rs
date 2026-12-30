//! Only a completed manual rollout may opt in a specific return copy. A later
//! change to the tree cancels that approval, even if the original name is reused.
use super::{RETENTION, no_mounts};
use crate::{Result, files};
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{fs, os::unix::fs::MetadataExt, path::Path, sync::LazyLock};

const BASE: &str = "/var/backups";
// New copies use homelab-rollback-<id>. Also accept the existing manual rollout formats.
// The host-files restore point, database exports and service backups never qualify.
static NAME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^homelab-(?:rollback-[A-Za-z0-9][A-Za-z0-9_.-]{0,95}|cutover-[0-9]+\.[0-9]+-[a-f0-9]{8}|v[0-9]+-(?:alpha|beta|rc)[0-9]+-[0-9]{8}|(?:alpha|beta|rc)[0-9]+\.[A-Za-z0-9_-]{8})$").unwrap()
});

struct CopyState {
    fingerprint: String,
    expires: i64,
    bytes: u64,
}

fn inspect(dir: &Path) -> Result<CopyState> {
    files::directory(dir, true)?;
    no_mounts(dir)?;
    let mut pending = vec![dir.to_owned()];
    let mut digest = Sha256::new();
    let mut latest = 0;
    let mut bytes = 0u64;
    let mut entries = 0;
    while let Some(path) = pending.pop() {
        let meta = fs::symlink_metadata(&path)?;
        if meta.uid() != 0 || meta.mode() & 0o022 != 0 || path.ends_with(".keep") {
            return Err("rollback_untrusted_or_protected".into());
        }
        if meta.is_dir() {
            let mut children = Vec::new();
            for child in fs::read_dir(&path)? {
                entries += 1;
                if entries > 10_000 {
                    return Err("rollback_too_many_entries".into());
                }
                children.push(child?.path());
            }
            children.sort_unstable();
            pending.extend(children);
        } else if meta.is_file() && meta.nlink() == 1 {
            bytes = bytes.checked_add(meta.len()).ok_or("rollback_size")?;
        } else {
            return Err("rollback_unexpected_file_type".into());
        }
        latest = latest.max(meta.mtime()).max(meta.ctime());
        digest.update(path.as_os_str().as_encoded_bytes());
        digest.update([0]);
        for field in [
            meta.ino(),
            meta.len(),
            meta.ctime() as u64,
            meta.ctime_nsec() as u64,
            meta.mtime() as u64,
            meta.mtime_nsec() as u64,
        ] {
            digest.update(field.to_le_bytes());
        }
    }
    if bytes == 0 || latest <= 0 {
        return Err("rollback_empty".into());
    }
    Ok(CopyState {
        fingerprint: hex::encode(digest.finalize()),
        expires: latest + RETENTION + 1,
        bytes,
    })
}

fn locked_base() -> Result<(fs::File, &'static Path)> {
    let base = Path::new(BASE);
    files::trusted_ancestors(base)?;
    files::directory(base, false)?;
    let lock = fs::File::open(base)?;
    lock.try_lock()?;
    Ok((lock, base))
}

pub(super) fn complete(name: &str) -> Result<Value> {
    if !NAME.is_match(name) {
        return Err("invalid_rollback_name".into());
    }
    let (_lock, base) = locked_base()?;
    let state = inspect(&base.join(name))?;
    files::replace(
        &base.join(format!(".{name}.completed")),
        state.fingerprint.as_bytes(),
        None,
    )?;
    Ok(json!({"completed":name,"expiresAt":DateTime::from_timestamp_secs(state.expires)}))
}

fn reviewed(dir: &Path, receipt: &Path, registered: bool) -> Result<CopyState> {
    let state = inspect(dir)?;
    if registered {
        files::private_file(receipt)?;
        if files::read(receipt, 64)? != state.fingerprint.as_bytes() {
            return Err("completed_rollback_changed".into());
        }
    }
    Ok(state)
}

pub(super) fn run(apply: bool) -> Result<Value> {
    let (_lock, base) = locked_base()?;
    let now = Utc::now().timestamp();
    let mut copies = Vec::new();
    let mut blocked = false;
    for entry in fs::read_dir(base)? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(name) = name.to_str().filter(|s| NAME.is_match(s)) else {
            continue;
        };
        let receipt = base.join(format!(".{name}.completed"));
        let registered = receipt.try_exists()?;
        if !registered && apply {
            continue;
        }
        let dir = entry.path();
        let held = entry.file_type()?.is_dir()
            && fs::symlink_metadata(dir.join(".keep")).is_ok();
        let state = if held {
            None
        } else {
            reviewed(&dir, &receipt, registered).ok()
        };
        let Some(state) = state else {
            blocked |= registered && !held;
            copies.push(
                json!({"name":name,"completed":registered,"due":false,"removed":false,
                "status":if held {"protected"}else{"review"}}),
            );
            continue;
        };
        let due = registered && now >= state.expires;
        if apply && due {
            fs::remove_dir_all(dir)?;
            fs::remove_file(receipt)?;
        }
        copies.push(json!({"name":name,"bytes":state.bytes,"completed":registered,
            "expiresAt":DateTime::from_timestamp_secs(state.expires),"due":due,"removed":apply&&due}));
    }
    if apply && blocked {
        return Err("review_changed_rollbacks".into());
    }
    Ok(json!({"rollbacks":copies}))
}
