//! Private broker storage. Container output is staged until the broker confirms its exit.
use crate::commit_id;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    time::{Duration, SystemTime},
};
use tempfile::NamedTempFile;

pub const DIRECTORY: &str = "/var/lib/mira/workspaces";
const LIMIT: u64 = 96 << 20;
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
    store: &'a Store,
    key: String,
    temp: NamedTempFile,
    size: u64,
}

pub fn key(owner: &str, conversation: &str) -> String {
    let json = serde_json::to_vec(&[owner, conversation]).expect("strings are JSON");
    hex::encode(Sha256::digest(json))
}

/// Where a task's source preparation saves. A task has one archive whatever commit it
/// was bootstrapped on, so each save replaces the one from an earlier main.
pub fn task_key(chat_key: &str, task: uuid::Uuid) -> String {
    key(chat_key, &task.to_string())
}

fn is_key(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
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

    /// Keep room for the archive `key` until the reservation ends, so the workspace that
    /// saves it there can, however many others save first. A full store gives up its
    /// least recently saved archive. Fails only when open workspaces hold every place.
    pub fn reserve(self: &Arc<Self>, key: &str) -> io::Result<Reservation> {
        let _lock = self.lock()?;
        let mut reserved = self.admit_locked(key)?;
        *reserved.entry(key.to_owned()).or_default() += 1;
        Ok(Reservation {
            store: Arc::clone(self),
            key: key.to_owned(),
        })
    }

    /// Make sure the store has a place for the archive `key`. One that is saved or held
    /// by an open workspace has it already. Otherwise the least recently saved archives
    /// no open workspace holds are removed until there is one: their edits are the ones
    /// least likely to be continued, and refusing new work for them would stop Mira for
    /// up to a week.
    fn admit_locked(
        &self,
        key: &str,
    ) -> io::Result<MutexGuard<'_, BTreeMap<String, usize>>> {
        let path = self.archive(key)?;
        let archived = self.sweep_locked()?;
        let reserved = self.reserved();
        if reserved.contains_key(key) || fs::symlink_metadata(&path).is_ok() {
            return Ok(reserved);
        }
        let saved = |key: &str| {
            self.archive(key)
                .is_ok_and(|path| fs::symlink_metadata(path).is_ok())
        };
        let pending = reserved.keys().filter(|key| !saved(key)).count();
        let excess = (archived + pending + 1).saturating_sub(CAPACITY);
        if excess == 0 {
            return Ok(reserved);
        }
        let mut idle = Vec::new();
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(other) = name.to_str().and_then(|n| n.strip_suffix(".tar.gz"))
            else {
                continue;
            };
            if !is_key(other)
                || reserved.contains_key(other)
                || !entry.file_type()?.is_file()
            {
                continue;
            }
            idle.push((entry.metadata()?.modified()?, entry.path()));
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
        Ok(reserved)
    }

    fn lock(&self) -> io::Result<File> {
        let dir = File::open(&self.root)?;
        dir.lock()?;
        Ok(dir)
    }

    fn archive(&self, key: &str) -> io::Result<PathBuf> {
        if !is_key(key) {
            return Err(invalid());
        }
        Ok(self.root.join(format!("{key}.tar.gz")))
    }

    fn sweep_locked(&self) -> io::Result<usize> {
        let now = SystemTime::now();
        let reserved = self.reserved().keys().cloned().collect::<BTreeSet<_>>();
        let mut retained = 0;
        for entry in fs::read_dir(&self.root)? {
            let entry = entry?;
            let name = entry.file_name();
            let Some((key, suffix)) = name.to_str().and_then(|n| n.split_once('.'))
            else {
                continue;
            };
            if !is_key(key) || !entry.file_type()?.is_file() {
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
            let age = now.duration_since(meta.modified()?).unwrap_or_default();
            // An open workspace's archive stays until the workspace has saved over it.
            let kept = archive && reserved.contains(key);
            if !kept && age > if archive { WEEK } else { HOUR } {
                match fs::remove_file(entry.path()) {
                    Err(e) if e.kind() == io::ErrorKind::NotFound => (),
                    result => result?,
                }
            } else if archive {
                retained += 1;
            }
        }
        Ok(retained)
    }

    pub fn sweep(&self) -> io::Result<usize> {
        let _lock = self.lock()?;
        self.sweep_locked()
    }

    pub fn load(&self, key: &str) -> io::Result<Option<Checkpoint>> {
        let path = self.archive(key)?;
        let _lock = self.lock()?;
        self.sweep_locked()?;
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

    /// Resume edits for this task on the bootstrapped main commit, including edits
    /// made before the operator refreshed the task's selected dependency versions.
    /// Edits saved on an earlier main are not carried over: the workspace starts from
    /// the new main and its save replaces them.
    pub fn load_preparation(
        &self,
        chat_key: &str,
        task: uuid::Uuid,
        base: &str,
    ) -> io::Result<Option<Checkpoint>> {
        if !is_key(chat_key) || !commit_id(base) {
            return Err(invalid());
        }
        let current = |saved: &Checkpoint| saved.revision == base;
        Ok(match self.load(&task_key(chat_key, task))? {
            Some(saved) => Some(saved).filter(current),
            // Previous releases saved source work under the chat key. Never overwrite
            // that archive, even when importing it into a matching preparation.
            None => self.load(chat_key)?.filter(current),
        })
    }

    pub fn stage(&self, key: &str, revision: &str) -> io::Result<Staged<'_>> {
        if !is_key(key) || !commit_id(revision) {
            return Err(invalid());
        }
        let mut temp = tempfile::Builder::new()
            .prefix(&format!("{key}."))
            .rand_bytes(16)
            .suffix(".tmp")
            .tempfile_in(&self.root)?;
        writeln!(temp, "{revision}")?;
        Ok(Staged {
            store: self,
            key: key.into(),
            temp,
            size: 0,
        })
    }
}

impl Write for Staged<'_> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() as u64 > LIMIT - self.size {
            return Err(io::Error::other("The retained workspace exceeds 96 MiB."));
        }
        let n = self.temp.write(data)?;
        self.size += n as u64;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.temp.flush()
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
        let dir = self.store.lock()?;
        let path = self.store.archive(&self.key)?;
        match fs::symlink_metadata(&path) {
            Ok(m) if !m.is_file() => return Err(invalid()),
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => (),
        }
        drop(self.store.admit_locked(&self.key)?);
        self.temp.as_file().sync_all()?;
        self.temp.persist(path)?;
        dir.sync_all()
    }
}
