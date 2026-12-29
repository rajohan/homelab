//! Programs whose units name one stable path that links to the installed version beside
//! it, for example `alloy` -> `alloy-1.22.0`. An update adds the new version, switches the
//! link and keeps the version it replaced.
use crate::Result;
use std::{
    fs,
    path::{Path, PathBuf},
};

/// The stable path of each such program.
const STABLE: [&str; 6] = [
    "/usr/local/libexec/homelab-logging/alloy",
    "/usr/local/libexec/homelab-logging/loki",
    "/usr/local/lib/homelab-edge/traefik",
    "/usr/local/libexec/smartctl_exporter",
    "/usr/local/bin/crowdsec",
    "/usr/local/bin/cscli",
];

/// Whether `candidate` is `name` followed by a version, as in `loki-3.7.11`.
pub(super) fn versioned(name: &str, candidate: &str) -> bool {
    candidate
        .strip_prefix(name)
        .and_then(|rest| rest.strip_prefix('-'))
        .is_some_and(|version| {
            version.starts_with(|c: char| c.is_ascii_digit())
                && version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        })
}

fn name(path: &Path) -> Result<&str> {
    path.file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "invalid_native_path".into())
}

/// The versioned file `path` links to, or nothing when `path` is not a link. A link is
/// only accepted when it names a version of the same program in its own directory.
pub(super) fn current(path: &Path) -> Result<Option<PathBuf>> {
    if !fs::symlink_metadata(path)?.file_type().is_symlink() {
        return Ok(None);
    }
    let parent = path.parent().ok_or("invalid_native_path")?;
    if !path.is_absolute() || parent.canonicalize()? != parent {
        return Err("native_path_changed".into());
    }
    let target = fs::read_link(path)?;
    let target = target
        .to_str()
        .filter(|target| versioned(name(path).unwrap_or_default(), target))
        .ok_or("native_path_changed")?;
    let file = parent.join(target);
    if !fs::symlink_metadata(&file)?.is_file() {
        return Err("native_path_changed".into());
    }
    Ok(Some(file))
}

/// Points `link` at `file`, which is beside it, in one step. `scratch` is a directory on
/// the same file system that holds the new link until it takes the old one's place.
#[cfg(unix)]
pub(super) fn point(link: &Path, file: &Path, scratch: &Path) -> Result<()> {
    let staged = scratch.join("link");
    match fs::remove_file(&staged) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => {}
    }
    std::os::unix::fs::symlink(name(file)?, &staged)?;
    fs::rename(&staged, link)?;
    fs::File::open(link.parent().ok_or("invalid_native_path")?)?.sync_all()?;
    Ok(())
}
#[cfg(not(unix))]
pub(super) fn point(_: &Path, _: &Path, _: &Path) -> Result<()> {
    Err("native_install_requires_linux".into())
}

/// Turns the plain file at the stable `path` into a link to that same file under its
/// versioned name, and returns that name. The path answers at every moment.
#[cfg(unix)]
pub(super) fn keep(path: &Path, version: &str, scratch: &Path) -> Result<PathBuf> {
    use std::os::unix::fs::MetadataExt;
    let program = name(path)?;
    let file = format!("{program}-{version}");
    if !versioned(program, &file) {
        return Err("native_version_changed".into());
    }
    let kept = path.with_file_name(file);
    if let Err(e) = fs::hard_link(path, &kept) {
        // A run that was interrupted here left the name behind. It is used again when
        // it is this very file; anything else under that name stops the update.
        let (ours, theirs) = (fs::symlink_metadata(path)?, fs::symlink_metadata(&kept)?);
        if e.kind() != std::io::ErrorKind::AlreadyExists
            || !theirs.is_file()
            || (ours.dev(), ours.ino()) != (theirs.dev(), theirs.ino())
        {
            return Err("native_path_changed".into());
        }
    }
    if let Err(e) = point(path, &kept, scratch) {
        // The link may be in place already, and then the kept name is all it leads to.
        if fs::symlink_metadata(path).is_ok_and(|found| found.is_file()) {
            let _ = fs::remove_file(&kept);
        }
        return Err(e);
    }
    Ok(kept)
}
#[cfg(not(unix))]
pub(super) fn keep(_: &Path, _: &str, _: &Path) -> Result<PathBuf> {
    Err("native_install_requires_linux".into())
}

/// Removes the versions of `link`'s program that are neither of the two given ones.
pub(super) fn prune(link: &Path, keep: [&Path; 2]) -> Result<()> {
    let program = name(link)?;
    for entry in fs::read_dir(link.parent().ok_or("invalid_native_path")?)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_file()
            && entry
                .file_name()
                .to_str()
                .is_some_and(|file| versioned(program, file))
            && !keep.contains(&path.as_path())
        {
            fs::remove_file(path)?;
        }
    }
    Ok(())
}

/// Whether the path is one of the stable paths the units of this release name.
pub(crate) fn stable(path: &Path) -> bool {
    STABLE.iter().any(|stable| Path::new(stable) == path)
}
