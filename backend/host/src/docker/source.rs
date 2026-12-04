use crate::Result;
use std::{
    fs::{File, Metadata, OpenOptions},
    io::{Read, Write},
    path::Path,
};

pub(super) struct Source {
    original: File,
    identity: Metadata,
    pub bytes: Vec<u8>,
}
impl Source {
    pub fn open(path: &Path) -> Result<Self> {
        if !path.is_absolute() || path.canonicalize()? != path {
            return Err("compose_path_changed".into());
        }
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        }
        let mut original = options.open(path)?;
        let stat = original.metadata()?;
        if !stat.is_file() || stat.len() > 2_000_000 {
            return Err("invalid_compose_source".into());
        }
        let mut bytes = Vec::new();
        (&mut original).take(2_000_001).read_to_end(&mut bytes)?;
        if bytes.len() > 2_000_000 || !same_file(&stat, &original.metadata()?)? {
            return Err("invalid_compose_source".into());
        }
        Ok(Self {
            original,
            identity: stat,
            bytes,
        })
    }
    pub fn replace(&self, path: &Path, bytes: &[u8]) -> Result<Self> {
        let parent = path.parent().ok_or("invalid_compose_source")?;
        let mut temp = tempfile::Builder::new()
            .prefix(".homelab-update-")
            .tempfile_in(parent)?;
        temp.write_all(bytes)?;
        #[cfg(target_os = "linux")]
        crate::files::copy_access(temp.as_file(), Some(&self.original))?;
        temp.as_file().sync_all()?;
        let observed = Self::open(path)?;
        if observed.bytes != self.bytes
            || !same_file(&self.identity, &self.original.metadata()?)?
            || !same_file(&self.identity, &observed.identity)?
        {
            return Err("compose_source_changed".into());
        }
        let original = temp.persist(path)?;
        File::open(parent)?.sync_all()?;
        Ok(Self {
            identity: original.metadata()?,
            original,
            bytes: bytes.to_vec(),
        })
    }
}

#[cfg(unix)]
fn same_file(a: &Metadata, b: &Metadata) -> Result<bool> {
    use std::os::unix::fs::MetadataExt;
    Ok(a.dev() == b.dev()
        && a.ino() == b.ino()
        && a.ctime() == b.ctime()
        && a.ctime_nsec() == b.ctime_nsec())
}
#[cfg(not(unix))]
fn same_file(_: &Metadata, _: &Metadata) -> Result<bool> {
    Err("compose_updates_require_linux".into())
}
