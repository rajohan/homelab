//! Main's per-user freedesktop trash. Run as the owner and never open the
//! original path from a .trashinfo file. Unknown or unpaired items stay put.
use super::{RETENTION, no_mounts};
use crate::{Result, files};
use chrono::{Local, NaiveDateTime, TimeZone, Utc};
use serde_json::{Value, json};
use std::{
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

fn deletion_date(data: &[u8]) -> Option<i64> {
    let mut lines = std::str::from_utf8(data).ok()?.lines();
    if lines.next()? != "[Trash Info]" {
        return None;
    }
    let mut date = None;
    let mut path = false;
    for line in lines {
        if let Some(value) = line.strip_prefix("DeletionDate=") {
            if date.is_some() {
                return None;
            }
            let local = NaiveDateTime::parse_from_str(value, "%Y-%m-%dT%H:%M:%S").ok()?;
            date = Some(Local.from_local_datetime(&local).latest()?.timestamp());
        } else if let Some(value) = line.strip_prefix("Path=") {
            if path || value.is_empty() {
                return None;
            }
            path = true;
        }
    }
    date.filter(|_| path)
}

fn unchanged(path: &Path, original: &fs::Metadata) -> bool {
    fs::symlink_metadata(path).is_ok_and(|now| {
        now.dev() == original.dev()
            && now.ino() == original.ino()
            && now.ctime() == original.ctime()
            && now.ctime_nsec() == original.ctime_nsec()
    })
}

pub(super) fn run(apply: bool) -> Result<Value> {
    let home = PathBuf::from(std::env::var_os("HOME").ok_or("missing_home")?);
    if home.parent() != Some(Path::new("/home")) || unsafe { libc::geteuid() } < 1000 {
        return Err("invalid_trash_account".into());
    }
    files::directory(&home, false)?;
    let root = home.join(".local/share/Trash");
    if !root.try_exists()? {
        return Ok(json!({"items":0,"due":0,"removed":0}));
    }
    files::directory(&root, true)?;
    let files_dir = root.join("files");
    let info_dir = root.join("info");
    for dir in [&files_dir, &info_dir] {
        files::directory(dir, false)?;
        no_mounts(dir)?;
    }
    let lock = fs::File::open(&root)?;
    lock.try_lock()?;
    let cutoff = Utc::now().timestamp() - RETENTION;
    let (mut items, mut due, mut removed) = (0, 0, 0);
    for entry in fs::read_dir(files_dir)? {
        let item = entry?;
        items += 1;
        let mut name = item.file_name();
        name.push(".trashinfo");
        let info = info_dir.join(name);
        let Ok(meta) = fs::symlink_metadata(&info) else {
            continue;
        };
        let data = item.metadata()?;
        if !meta.is_file()
            || meta.nlink() != 1
            || meta.ctime() >= cutoff
            || meta.mtime() >= cutoff
            || data.ctime() >= cutoff
            || data.mtime() >= cutoff
            || !files::read(&info, 16384)
                .ok()
                .and_then(|v| deletion_date(&v))
                .is_some_and(|d| d <= cutoff)
        {
            continue;
        }
        due += 1;
        if !apply {
            continue;
        }
        let path = item.path();
        if !unchanged(&info, &meta) || !unchanged(&path, &data) {
            return Err("trash_changed".into());
        }
        if data.is_dir() {
            fs::remove_dir_all(path)?;
        } else {
            fs::remove_file(path)?;
        }
        if !unchanged(&info, &meta) {
            return Err("trash_changed".into());
        }
        fs::remove_file(info)?;
        removed += 1;
    }
    Ok(json!({"items":items,"due":due,"removed":removed}))
}
