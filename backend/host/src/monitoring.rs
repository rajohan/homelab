//! Shared by the monitoring collectors: bounded read-only commands and atomic text files.

use crate::{Result, command};
use std::{
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::ExitStatus,
    time::Duration,
};

const SEARCH: [&str; 4] = ["/usr/sbin", "/usr/bin", "/sbin", "/bin"];

/// Run a system tool by name with a fixed search path and without standard input or error.
pub(crate) async fn read_only(
    args: &[&str],
    limit: Duration,
) -> Result<(ExitStatus, String)> {
    let (name, rest) = args.split_first().ok_or("missing_command")?;
    let path = SEARCH
        .iter()
        .map(|dir| format!("{dir}/{name}"))
        .find(|path| Path::new(path).is_file())
        .ok_or("missing_command")?;
    let mut prepared = command::prepared(&path, rest, false, None)?;
    prepared
        .env("PATH", "/usr/sbin:/usr/bin:/sbin:/bin")
        .env_remove("HOME");
    let (status, text, _) = command::capture_command(prepared, None, limit).await?;
    Ok((status, text))
}

pub(crate) fn short_hostname() -> Result<String> {
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    Ok(name.trim().split('.').next().unwrap_or("").to_owned())
}

pub(crate) fn unix_time() -> Result<f64> {
    Ok(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs_f64())
}

/// Where a collector publishes a file and what its directory must look like.
pub(crate) struct Output<'a> {
    pub prefix: &'a str,
    pub mode: u32,
    pub root_directory: bool,
    pub forbidden: u32,
}

/// Replace a file through a synced temporary file in the same directory. The directory
/// must be canonical, and neither it nor the target may be a symbolic link.
pub(crate) fn publish(path: &Path, data: &[u8], output: &Output) -> Result<()> {
    let parent = path.parent().ok_or("unexpected_output_directory")?;
    let info = fs::symlink_metadata(parent)?;
    if !path.is_absolute()
        || parent.canonicalize()?.as_path() != parent
        || !info.is_dir()
        || (output.root_directory && info.uid() != 0)
        || info.mode() & output.forbidden != 0
    {
        return Err("unexpected_output_directory".into());
    }
    match fs::symlink_metadata(path) {
        Ok(target) if !target.is_file() => return Err("unexpected_output_target".into()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => (),
    }
    let mut temp = tempfile::Builder::new()
        .prefix(output.prefix)
        .tempfile_in(parent)?;
    // A restrictive unit umask must not hide metrics from the Node Exporter.
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(output.mode))?;
    temp.write_all(data)?;
    temp.as_file().sync_all()?;
    temp.persist(path)?;
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}
