use crate::Result;
use std::path::Path;
use std::{
    fs::{self, Metadata, OpenOptions},
    io::Read,
};
pub(crate) fn private_file(path: &Path) -> Result<()> {
    canonical(path)?;
    verified(&fs::symlink_metadata(path)?, false, true)
}

/// A file only root can change, such as configuration other accounts may read.
pub(crate) fn owned_file(path: &Path) -> Result<()> {
    canonical(path)?;
    verified(&fs::symlink_metadata(path)?, false, false)
}

/// A changed file belongs to the operator. Never overwrite it with an older proposal.
/// Syncing the parent is necessary because another process resumes after an upgrade.
pub(crate) fn replace(path: &Path, value: &[u8], expected: Option<&[u8]>) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().ok_or("path_changed")?;
    directory(parent, false)?;
    let mut temp = tempfile::Builder::new()
        .prefix(".release-")
        .tempfile_in(parent)?;
    temp.write_all(value)?;
    #[cfg(target_os = "linux")]
    preserve_access(temp.as_file(), path, expected.is_some())?;
    temp.as_file().sync_all()?;
    if let Some(expected) = expected {
        if read(path, 2_000_000)? != expected {
            return Err("configuration_changed".into());
        }
        temp.persist(path)?;
    } else {
        temp.persist_noclobber(path)?;
    }
    fs::File::open(parent)?.sync_all()?;
    Ok(())
}

#[cfg(target_os = "linux")]
fn preserve_access(to: &fs::File, path: &Path, existing: bool) -> Result<()> {
    use std::os::unix::fs::OpenOptionsExt;
    let source = if existing {
        let source = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        verified(&source.metadata()?, false, false)?;
        Some(source)
    } else {
        None
    };
    copy_access(to, source.as_ref())
}

#[cfg(target_os = "linux")]
pub(crate) fn copy_access(to: &fs::File, source: Option<&fs::File>) -> Result<()> {
    use std::os::{
        fd::AsRawFd,
        unix::fs::{MetadataExt, PermissionsExt},
    };
    const ACL: &std::ffi::CStr = c"system.posix_acl_access";
    fn acl(file: &fs::File) -> Result<Option<Vec<u8>>> {
        let fd = file.as_raw_fd();
        // Linux limits both a file's attribute list and individual values to 64 KiB.
        let mut bytes = vec![0u8; 65_536];
        let n = unsafe { libc::flistxattr(fd, bytes.as_mut_ptr().cast(), bytes.len()) };
        if n < 0 {
            let err = std::io::Error::last_os_error();
            return if err.raw_os_error() == Some(libc::ENOTSUP) {
                Ok(None)
            } else {
                Err(err.into())
            };
        }
        if n == 0 {
            return Ok(None);
        }
        if bytes[..n as usize] != *ACL.to_bytes_with_nul() {
            return Err("path_permissions".into());
        }
        let n = unsafe {
            libc::fgetxattr(fd, ACL.as_ptr(), bytes.as_mut_ptr().cast(), bytes.len())
        };
        if n < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        bytes.truncate(n as usize);
        Ok(Some(bytes))
    }
    let fd = to.as_raw_fd();
    let attr = if let Some(source) = source {
        let m = source.metadata()?;
        if m.mode() & 0o7000 != 0 {
            return Err("path_permissions".into());
        }
        if unsafe { libc::fchown(fd, m.uid(), m.gid()) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        to.set_permissions(fs::Permissions::from_mode(m.mode() & 0o777))?;
        acl(source)?
    } else {
        None
    };
    if let Some(value) = attr {
        if unsafe {
            libc::fsetxattr(fd, ACL.as_ptr(), value.as_ptr().cast(), value.len(), 0)
        } != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    } else if acl(to)?.is_some() && unsafe { libc::fremovexattr(fd, ACL.as_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok(())
}

pub(crate) fn require_space(file: &fs::File, additional: usize) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        let mut result = std::mem::MaybeUninit::<libc::statvfs>::uninit();
        if unsafe { libc::fstatvfs(file.as_raw_fd(), result.as_mut_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        let space = unsafe { result.assume_init() };
        if u128::from(space.f_bavail) * u128::from(space.f_frsize)
            < (1_u128 << 30) + additional as u128
        {
            return Err("backup_space".into());
        }
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (file, additional);
        Err("release_backup_requires_linux".into())
    }
}

fn verified(metadata: &Metadata, dir: bool, private: bool) -> Result<()> {
    if (dir && !metadata.is_dir()) || (!dir && !metadata.is_file()) {
        return Err("path_changed".into());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if metadata.uid() != unsafe { libc::geteuid() }
            || metadata.mode() & 0o022 != 0
            || private && metadata.mode() & 0o7777 != (if dir { 0o700 } else { 0o600 })
        {
            return Err("path_permissions".into());
        }
    }
    #[cfg(not(unix))]
    let _ = private;
    Ok(())
}
fn canonical(path: &Path) -> Result<()> {
    if !path.is_absolute() || path.canonicalize()?.as_path() != path {
        return Err("path_changed".into());
    }
    Ok(())
}
pub(crate) fn directory(path: &Path, private: bool) -> Result<()> {
    canonical(path)?;
    verified(&fs::symlink_metadata(path)?, true, private)
}
pub(crate) fn trusted_ancestors(file: &Path) -> Result<()> {
    for dir in file.ancestors().skip(1) {
        directory(dir, false)?;
    }
    Ok(())
}
pub(crate) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    canonical(path)?;
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let f = options.open(path)?;
    let st = f.metadata()?;
    verified(&st, false, false)?;
    if st.len() > limit as u64 {
        return Err("file_limit".into());
    }
    let mut bytes = Vec::new();
    f.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err("file_limit".into());
    }
    Ok(bytes)
}
