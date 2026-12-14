//! Private broker storage. Container output is staged until the broker confirms its exit.
use crate::{commit_id, valid_hash};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};
use tempfile::NamedTempFile;

pub const DIRECTORY: &str = "/var/lib/mira/workspaces";
pub(crate) const LIMIT: u64 = 96 << 20;
const CAPACITY: usize = 12;
const WEEK: Duration = Duration::from_secs(7 * 86400);
const HOUR: Duration = Duration::from_secs(3600);
const HEADER: u64 = 41;

pub struct Store {
    root: PathBuf,
    /// The archives open workspaces will save, with how many hold each. Capacity counts
    /// them as taken, and neither a sweep nor making room removes them until the
    /// workspaces close, so archives and reservations together never exceed `CAPACITY`.
    reserved: Mutex<BTreeMap<String, usize>>,
}

/// Room kept in the store for the archive one open workspace saves when it closes.
pub struct Reservation {
    store: Arc<Store>,
    key: String,
}
impl Drop for Reservation {
    fn drop(&mut self) {
        let mut reserved = self.store.reserved();
        if let Some(count) = reserved.get_mut(&self.key) {
            *count -= 1;
            if *count == 0 {
                reserved.remove(&self.key);
            }
        }
    }
}

pub struct Checkpoint {
    pub revision: String,
    pub archive: File,
}

pub struct Staged<'a> {
    room: &'a Reservation,
    temp: NamedTempFile,
}

fn key(owner: &str, conversation: &str) -> String {
    let json = serde_json::to_vec(&[owner, conversation]).expect("strings are JSON");
    hex::encode(Sha256::digest(json))
}

fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "Invalid retained workspace.")
}

fn open_regular(path: &Path) -> io::Result<File> {
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid());
    }
    Ok(file)
}

impl Store {
    /// The broker mounts this private directory. The guest receives no store mount.
    pub fn open(root: &Path) -> io::Result<Self> {
        let dir = fs::symlink_metadata(root)?;
        if !dir.is_dir()
            || dir.permissions().mode() & 0o077 != 0
            || root.canonicalize()? != root
        {
            return Err(invalid());
        }
        Ok(Self {
            root: root.into(),
            reserved: Mutex::default(),
        })
    }

    fn reserved(&self) -> MutexGuard<'_, BTreeMap<String, usize>> {
        self.reserved.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reserve one archive before bootstrap. Task preparation and ordinary chat
    /// edits have independent keys even when both use the same Git revision.
    pub fn reserve(
        self: &Arc<Self>,
        owner: &str,
        conversation: uuid::Uuid,
        task: Option<uuid::Uuid>,
    ) -> io::Result<Reservation> {
        let chat = key(owner, &conversation.to_string());
        let key = match task {
            Some(task) => key(&chat, &task.to_string()),
            None => chat,
        };
        let _lock = self.lock()?;
        let mut reserved = self.reserved();
        let idle = self.sweep_locked(&reserved)?;
        let archive = self.archive(&key);
        if !reserved.contains_key(&key) && !idle.iter().any(|(_, path)| *path == archive)
        {
            Self::make_room(idle, reserved.len())?;
        }
        *reserved.entry(key.clone()).or_default() += 1;
        Ok(Reservation {
            store: Arc::clone(self),
            key,
        })
    }

    /// Evict the least recently saved idle archives. Each reserved key counts
    /// once regardless of whether its first save has happened yet.
    fn make_room(mut idle: Vec<(SystemTime, PathBuf)>, held: usize) -> io::Result<()> {
        let excess = (idle.len() + held + 1).saturating_sub(CAPACITY);
        if excess == 0 {
            return Ok(());
        }
        if idle.len() < excess {
            return Err(io::Error::other(
                "Open workspaces hold every retained workspace place.",
            ));
        }
        idle.sort();
        for (_, path) in idle.into_iter().take(excess) {
            match fs::remove_file(path) {
                Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                result => result?,
            }
        }
        Ok(())
    }

    fn lock(&self) -> io::Result<File> {
        let dir = File::open(&self.root)?;
        dir.lock()?;
        Ok(dir)
    }

    fn archive(&self, key: &str) -> PathBuf {
        self.root.join(format!("{key}.tar.gz"))
    }

    fn sweep_locked(
        &self,
        reserved: &BTreeMap<String, usize>,
    ) -> io::Result<Vec<(SystemTime, PathBuf)>> {
        let now = SystemTime::now();
        let mut idle = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some((key, suffix)) = name.to_str().and_then(|n| n.split_once('.'))
            else {
                continue;
            };
            if !valid_hash(key) || !entry.file_type()?.is_file() {
                continue;
            }
            let archive = suffix == "tar.gz";
            let temp = suffix.strip_suffix(".tmp").is_some_and(|id| {
                (id.len() == 36 && id.bytes().all(|b| b == b'-' || b.is_ascii_hexdigit()))
                    || (id.len() == 16 && id.bytes().all(|b| b.is_ascii_alphanumeric()))
            });
            if !archive && !temp {
                continue;
            }
            let meta = match entry.metadata() {
                Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
                result => result?,
            };
            let modified = meta.modified()?;
            let age = now.duration_since(modified).unwrap_or_default();
            // An open workspace's archive stays until the workspace has saved over it.
            if archive && reserved.contains_key(key) {
                continue;
            }
            if age > if archive { WEEK } else { HOUR } {
                match fs::remove_file(entry.path()) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    result => result?,
                }
            } else if archive {
                idle.push((modified, entry.path()));
            }
        }
        Ok(idle)
    }

    pub fn sweep(&self) -> io::Result<()> {
        let _lock = self.lock()?;
        self.sweep_locked(&self.reserved())?;
        Ok(())
    }
}

impl Reservation {
    /// The reservation protects this archive from eviction until the guest closes.
    pub fn load(&self) -> io::Result<Option<Checkpoint>> {
        let path = self.store.archive(&self.key);
        let _lock = self.store.lock()?;
        let mut file = match open_regular(&path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
            result => result?,
        };
        if !(HEADER + 1..=HEADER + LIMIT).contains(&file.metadata()?.len()) {
            return Err(invalid());
        }
        let mut bytes = [0; HEADER as usize];
        file.read_exact(&mut bytes)?;
        let revision = std::str::from_utf8(&bytes[..40]).map_err(|_| invalid())?;
        if bytes[40] != b'\n' || !commit_id(revision) {
            return Err(invalid());
        }
        Ok(Some(Checkpoint {
            revision: revision.into(),
            archive: file,
        }))
    }

    pub fn stage(&self, revision: &str) -> io::Result<Staged<'_>> {
        if !commit_id(revision) {
            return Err(invalid());
        }
        let mut temp = tempfile::Builder::new()
            .prefix(&format!("{}.", self.key))
            .rand_bytes(16)
            .suffix(".tmp")
            .tempfile_in(&self.store.root)?;
        writeln!(temp, "{revision}")?;
        Ok(Staged { room: self, temp })
    }
}

impl Staged<'_> {
    /// A cloned descriptor shares the archive offset after the revision header.
    /// The producer bounds the stream and commit checks the on-disk size independently.
    pub fn async_writer(&self) -> io::Result<tokio::fs::File> {
        self.temp
            .as_file()
            .try_clone()
            .map(tokio::fs::File::from_std)
    }

    /// Call only after the producing guest exited successfully and the entire stream arrived.
    pub fn commit(self) -> io::Result<()> {
        if !(HEADER + 1..=HEADER + LIMIT).contains(&self.temp.as_file().metadata()?.len())
        {
            return Err(invalid());
        }
        let dir = self.room.store.lock()?;
        let path = self.room.store.archive(&self.room.key);
        match fs::symlink_metadata(&path) {
            Ok(m) if !m.is_file() => return Err(invalid()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
        self.temp.as_file().sync_all()?;
        self.temp.persist(path)?;
        dir.sync_all()
    }
}
