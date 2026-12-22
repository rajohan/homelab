//! OpenSSH forced command for the terminal identity. Only this process constructs
//! the managed file. Its caller never supplies a path, key options or file text.
use homelab_browser::wire::ssh::{
    access::{COMMAND, MAX_KEYS, Operation, Outcome},
    fingerprint, valid_fingerprint,
};
use std::{
    collections::BTreeMap,
    env,
    fs::OpenOptions,
    io::{self, IsTerminal, Read, Write},
    os::unix::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawFd,
    },
    path::Path,
};
use uuid::Uuid;

#[path = "ssh_access/recovery.rs"]
pub(crate) mod recovery;
use recovery::Terminal;

const HEADER: &str = "# Homelab Windows SSH access v1\n";
type Keys = BTreeMap<String, Uuid>;
type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn render(terminal: Option<&Terminal>, keys: &Keys) -> String {
    let mut text = HEADER.to_owned();
    if let Some(terminal) = terminal {
        text.push_str(&terminal.rule());
        text.push_str(" homelab-terminal\n");
    }
    for (key, computer) in keys {
        text.push_str(&format!("ssh-ed25519 {key} homelab-pc-{computer}\n"));
    }
    text
}

// Only a local restore can install the optional, restricted terminal identity.
// Enrolling and revoking PCs must preserve that line byte for byte.
fn parse(text: &str, ha: bool) -> Option<(Option<Terminal>, Keys)> {
    let mut rows = text.strip_prefix(HEADER)?.lines().peekable();
    let terminal = if rows.peek().is_some_and(|s| s.starts_with("restrict,")) {
        Some(Terminal::parse(rows.next()?, ha)?)
    } else {
        None
    };
    let mut keys = Keys::new();
    for row in rows {
        let (key, raw) = row
            .strip_prefix("ssh-ed25519 ")?
            .split_once(" homelab-pc-")?;
        let computer = Uuid::parse_str(raw).ok()?;
        fingerprint(key)?;
        if computer.is_nil()
            || terminal.as_ref().is_some_and(|t| t.key == key)
            || keys.len() >= MAX_KEYS
            || keys.insert(key.to_owned(), computer).is_some()
        {
            return None;
        }
    }
    (render(terminal.as_ref(), &keys) == text).then_some((terminal, keys))
}

fn read(path: &Path, owner: Option<u32>) -> Result<Option<Vec<u8>>> {
    let file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let meta = file.metadata()?;
    let limit = if owner.is_some() { 8192 } else { 1 << 20 };
    if !meta.is_file()
        || meta.len() > limit
        || owner.is_some_and(|uid| {
            meta.uid() != uid || meta.mode() & 0o7777 != 0o600 || meta.nlink() != 1
        })
    {
        return Err("unsafe key file".into());
    }
    let mut bytes = Vec::new();
    file.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != meta.len() {
        return Err("key file changed".into());
    }
    Ok(Some(bytes))
}

enum Change {
    Remote(Operation),
    Restore(Terminal),
}

fn apply(directory: &Path, uid: u32, change: Change) -> Result<Outcome> {
    let lock = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(directory)?;
    let meta = lock.metadata()?;
    if meta.uid() != uid || meta.mode() & 0o7777 != 0o700 {
        return Ok(Outcome::Conflict);
    }
    lock.try_lock()?;
    // Resolve every operation relative to the same directory we locked.
    let dir = Path::new("/proc/self/fd").join(lock.as_raw_fd().to_string());
    let file = dir.join("authorized_keys2");
    let previous = read(&file, Some(uid))?;
    let (mut terminal, mut keys) = match previous.as_deref() {
        Some(bytes) => {
            parse(std::str::from_utf8(bytes)?, uid == 0).ok_or("foreign key file")?
        }
        None => (None, Keys::new()),
    };
    // Never shadow a restricted key from one of sshd's other authorization files.
    let external = |key: &str, approved: Option<&Terminal>| -> Result<bool> {
        let system = if uid == 0 { "root" } else { "rajohan" };
        let mut found = false;
        for path in [
            dir.join("authorized_keys"),
            Path::new("/etc/ssh").join(format!("homelab-authorized-keys.{system}")),
        ] {
            let Some(data) = read(&path, None)? else {
                continue;
            };
            for row in data.split(|&b| b == b'\n') {
                if !row.windows(key.len()).any(|s| s == key.as_bytes()) {
                    continue;
                }
                let Some(expected) = approved else {
                    return Ok(true);
                };
                // A previously approved deployment may already use the primary
                // file. Accept its exact rule once, with any trailing comment.
                if found
                    || !row
                        .strip_prefix(expected.rule().as_bytes())
                        .is_some_and(|tail| {
                            tail.is_empty()
                                || tail.starts_with(b" ")
                                || tail.starts_with(b"\t")
                        })
                {
                    return Err("conflicting terminal rule".into());
                }
                found = true;
            }
        }
        Ok(found)
    };
    match change {
        Change::Restore(approved) => {
            if external(&approved.key, Some(&approved))? {
                if terminal.is_some() || keys.contains_key(&approved.key) {
                    return Ok(Outcome::Conflict);
                }
            } else if terminal.as_ref() != Some(&approved) {
                if terminal.is_some() || !keys.is_empty() {
                    return Ok(Outcome::Conflict);
                }
                terminal = Some(approved);
            }
        }
        Change::Remote(Operation::Inspect {}) => (),
        Change::Remote(Operation::Grant { computer, key }) => {
            if computer.is_nil()
                || fingerprint(&key).is_none()
                || keys.get(&key).is_some_and(|owner| owner != &computer)
                || (keys.len() >= MAX_KEYS && !keys.contains_key(&key))
            {
                return Ok(Outcome::Conflict);
            }
            if terminal.as_ref().is_some_and(|t| t.key == key) || external(&key, None)? {
                return Ok(Outcome::External);
            }
            keys.insert(key, computer);
        }
        Change::Remote(Operation::Revoke {
            computer,
            fingerprint: expected,
        }) => {
            if computer.is_nil() || !valid_fingerprint(&expected) {
                return Ok(Outcome::Conflict);
            }
            if terminal
                .as_ref()
                .is_some_and(|t| fingerprint(&t.key).as_ref() == Some(&expected))
            {
                return Ok(Outcome::External);
            }
            if let Some((key, owner)) = keys
                .iter()
                .find(|(k, _)| fingerprint(k).as_ref() == Some(&expected))
            {
                if *owner != computer {
                    return Ok(Outcome::Conflict);
                }
                let key = key.clone();
                keys.remove(&key);
            }
        }
    }
    let next = render(terminal.as_ref(), &keys);
    if (previous.is_some() || terminal.is_some() || !keys.is_empty())
        && previous.as_deref() != Some(next.as_bytes())
    {
        let mut stage = tempfile::Builder::new()
            .prefix(".windows-keys.")
            .tempfile_in(&dir)?;
        stage.write_all(next.as_bytes())?;
        stage.as_file().sync_all()?;
        if read(&file, Some(uid))? != previous {
            return Ok(Outcome::Conflict);
        }
        if previous.is_some() {
            stage.persist(&file)?;
        } else {
            stage.persist_noclobber(&file)?;
        }
        lock.sync_all()?;
        if read(&file, Some(uid))?.as_deref() != Some(next.as_bytes()) {
            return Ok(Outcome::Conflict);
        }
    }
    Ok(Outcome::Ready {
        fingerprints: keys
            .into_iter()
            .map(|(key, computer)| (fingerprint(&key).expect("validated key"), computer))
            .collect(),
    })
}

pub(crate) fn run(home_assistant: bool) -> io::Result<()> {
    // SAFETY: geteuid has no preconditions.
    let uid = unsafe { libc::geteuid() };
    let (user, directory) = if home_assistant {
        ("root", "/data/.ssh")
    } else {
        ("rajohan", "/home/rajohan/.ssh")
    };
    let denied = || io::Error::from(io::ErrorKind::PermissionDenied);
    if env::var("SSH_ORIGINAL_COMMAND").as_deref() != Ok(COMMAND)
        || io::stdin().is_terminal()
        || io::stdout().is_terminal()
        || (uid == 0) != home_assistant
        || env::var("USER").as_deref() != Ok(user)
        || Path::new(&env::var_os("HOME").ok_or_else(denied)?)
            .join(".ssh")
            .canonicalize()?
            != Path::new(directory)
    {
        return Err(denied());
    }
    let mut output = io::stdout().lock();
    output.write_all(COMMAND.as_bytes())?;
    output.flush()?;
    // Read one complete, bounded request before opening or locking anything.
    let mut data = Vec::new();
    io::stdin().take(513).read_to_end(&mut data)?;
    if data.len() > 512 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let operation = serde_json::from_slice(&data)?;
    let outcome = apply(Path::new(directory), uid, Change::Remote(operation))
        .unwrap_or(Outcome::Conflict);
    serde_json::to_writer(&mut output, &outcome)?;
    output.flush()
}
