use super::*;
use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    os::{
        fd::AsRawFd,
        unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt},
    },
    path::PathBuf,
};

fn private_dir(path: &Path) -> io::Result<File> {
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    let m = f.metadata()?;
    if path.canonicalize()? != path
        || m.uid() != unsafe { libc::geteuid() }
        || m.mode() & 0o777 != 0o700
    {
        return Err(invalid());
    }
    Ok(f)
}
fn pinned(f: &File) -> PathBuf {
    PathBuf::from(format!("/proc/self/fd/{}", f.as_raw_fd()))
}

pub(super) fn prepare(root: &Path) -> io::Result<()> {
    let _directory = private_dir(root)?;
    let profile = match private_dir(&root.join("saved")) {
        Ok(f) => f,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let directory = pinned(&profile);
    let mut stale = Vec::new();
    for name in RUNTIME {
        let path = directory.join(name);
        let meta = match fs::symlink_metadata(&path) {
            Ok(m) => m,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        if meta.uid() != profile.metadata()?.uid()
            || !(if name == "DevToolsActivePort" {
                meta.is_file()
            } else {
                meta.is_symlink()
            })
        {
            return Err(invalid());
        }
        stale.push(path);
    }
    for file in stale {
        fs::remove_file(file)?;
    }
    Ok(())
}

pub(super) fn restore(root: &Path, records: Records) -> io::Result<()> {
    let directory = private_dir(root)?;
    let saved = pinned(&directory).join("saved");
    DirBuilder::new().mode(0o700).create(&saved)?;
    // This new, exclusive directory is populated completely before starting Chromium.
    for record in records.0 {
        let dest = saved.join(&record.name);
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(dest.parent().ok_or_else(invalid)?)?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(dest)?;
        let bytes = STANDARD.decode(record.data).map_err(|_| invalid())?;
        file.write_all(&bytes)?;
    }
    Ok(())
}

struct Capture {
    owner: u32,
    count: usize,
    total: usize,
    rows: Vec<Record>,
}
impl Capture {
    fn walk(&mut self, dir: &File, prefix: &str) -> io::Result<()> {
        let parent = pinned(dir);
        for entry in fs::read_dir(&parent)? {
            let name = entry?.file_name().into_string().map_err(|_| invalid())?;
            if prefix.is_empty() && RUNTIME.contains(&name.as_str()) {
                continue;
            }
            self.count += 1;
            let path = format!("{prefix}{name}");
            if self.count > ENTRIES || !relative(&path) {
                return Err(invalid());
            }
            let mut file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK | libc::O_NOFOLLOW)
                .open(parent.join(name))?;
            let before = file.metadata()?;
            if before.uid() != self.owner {
                return Err(invalid());
            }
            if before.is_dir() {
                self.walk(&file, &format!("{path}/"))?;
                continue;
            }
            let size = usize::try_from(before.len()).map_err(|_| invalid())?;
            if !before.is_file() || before.nlink() != 1 || size > CONTENT - self.total {
                return Err(invalid());
            }
            let bytes = limited(&mut file, size)?;
            if bytes.len() != size || changed(&before, &file.metadata()?) {
                return Err(invalid());
            }
            self.total += size;
            self.rows.push(Record {
                name: path,
                data: STANDARD.encode(bytes),
            });
        }
        Ok(())
    }
}
fn changed(before: &Metadata, after: &Metadata) -> bool {
    before.len() != after.len()
        || before.mtime() != after.mtime()
        || before.mtime_nsec() != after.mtime_nsec()
        || before.ctime() != after.ctime()
        || before.ctime_nsec() != after.ctime_nsec()
        || after.nlink() != 1
}
pub(super) fn capture(root: &Path) -> io::Result<Records> {
    let _directory = private_dir(root)?;
    let profile = private_dir(&root.join("saved"))?;
    let mut capture = Capture {
        owner: profile.metadata()?.uid(),
        count: 0,
        total: 0,
        rows: Vec::new(),
    };
    capture.walk(&profile, "")?;
    Ok(Records(capture.rows))
}
