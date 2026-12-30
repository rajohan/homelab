//! Local maintenance. Each scope has a separate, opt-in timer and a read-only preview.
mod kernels;
mod rollbacks;
mod trash;

use crate::{Result, host_files};
use serde_json::Value;
use std::{fs, path::Path};

const RETENTION: i64 = 30 * 24 * 60 * 60;

pub(crate) async fn run(args: &[String]) -> Result<Value> {
    let Some((scope, flags)) = args.split_first() else {
        return Err("missing_cleanup_scope".into());
    };
    let host = crate::short_hostname()?;
    let root = unsafe { libc::geteuid() } == 0;
    if let ("complete-rollback", [name]) = (scope.as_str(), flags)
        && root
        && host_files::ALL.contains(&host.as_str())
    {
        return rollbacks::complete(name);
    }
    if scope == "check-kernels" && root && matches!(host.as_str(), "pve" | "pbs") {
        kernels::check(flags).await?;
        return Ok(Value::Null);
    }
    let apply = match flags {
        [] => false,
        [flag] if flag == "--apply" => true,
        _ => return Err("invalid_cleanup_arguments".into()),
    };
    match scope.as_str() {
        "trash" if host == "main" && !root => trash::run(apply),
        "rollbacks" if root && host_files::ALL.contains(&host.as_str()) => {
            rollbacks::run(apply)
        }
        "kernels" if root && matches!(host.as_str(), "pve" | "pbs") => {
            kernels::run(apply).await
        }
        _ => Err("invalid_cleanup_scope_or_account".into()),
    }
}

// Reject bind mounts too. These directory roots contain only unescaped path components.
fn no_mounts(root: &Path) -> Result<()> {
    let prefix = root.to_str().ok_or("invalid_cleanup_path")?;
    if prefix
        .bytes()
        .any(|b| b.is_ascii_whitespace() || b == b'\\')
    {
        return Err("invalid_cleanup_path".into());
    }
    let mounts = fs::read_to_string("/proc/self/mountinfo")?;
    if mounts.is_empty() {
        return Err("missing_mount_table".into());
    }
    for line in mounts.lines() {
        let path = line.split(' ').nth(4).ok_or("invalid_mount_table")?;
        if Path::new(path).starts_with(root) {
            return Err("cleanup_contains_mount".into());
        }
    }
    Ok(())
}
