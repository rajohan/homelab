//! The receivers on Sentinel for the recovery archives of the Proxmox host and the backup
//! server. Each runs as the forced command of its own account and never extracts an archive.
use super::tools::{
    Step, Stop, code, interruptible, listing, lock, receive, sha256, sync_filesystem,
    umask_private,
};
use std::{
    ffi::{CStr, CString},
    fs,
    mem::MaybeUninit,
    os::unix::{ffi::OsStrExt, fs::MetadataExt},
    path::Path,
    time::Duration,
};

const PATH: Option<&str> = Some("/usr/bin:/bin");
const MAX_BYTES: u64 = 33_554_432;
const KEEP: usize = 3;

/// The checksum in `receive <sha256>`, which is the only transfer command.
fn expected(command: &str) -> Option<&str> {
    command.strip_prefix("receive ").filter(|sum| {
        sum.len() == 64 && sum.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    })
}

/// A name this receiver gave an archive: `<prefix><UTC time>-<random>.tar.gz`.
fn generated(name: &str, prefix: &str, random: usize) -> bool {
    let Some(rest) = name
        .strip_prefix(prefix)
        .and_then(|rest| rest.strip_suffix(".tar.gz"))
    else {
        return false;
    };
    let bytes = rest.as_bytes();
    bytes.len() == 17 + random
        && bytes[..8].iter().all(u8::is_ascii_digit)
        && bytes[8] == b'T'
        && bytes[9..15].iter().all(u8::is_ascii_digit)
        && bytes[15] == b'Z'
        && bytes[16] == b'-'
        && bytes[17..].iter().all(u8::is_ascii_alphanumeric)
}

/// The regular files in `storage` named `<prefix>*.tar.gz`, with their modification time.
fn archives(storage: &Path, prefix: &str) -> std::io::Result<Vec<((i64, i64), String)>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(storage)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if entry.file_type()?.is_file()
            && name.len() >= prefix.len() + 7
            && name.starts_with(prefix)
            && name.ends_with(".tar.gz")
        {
            let meta = entry.metadata()?;
            found.push(((meta.mtime(), meta.mtime_nsec()), name));
        }
    }
    Ok(found)
}

fn stamp() -> String {
    chrono::Utc::now().format("%Y%m%dT%H%M%SZ").to_string()
}

fn request() -> String {
    std::env::var("SSH_ORIGINAL_COMMAND").unwrap_or_default()
}

pub(super) async fn pve() -> Step<()> {
    umask_private();
    let storage = Path::new("/var/lib/pve-recovery/archives");
    let command = request();
    if command == "check" {
        println!("PVE recovery receiver ready");
        return Ok(());
    }
    let Some(expected) = expected(&command) else {
        return Err(Stop::new("Unsupported command"));
    };
    let Some(_lock) = lock(&storage.join(".receive.lock"))? else {
        return Err(Stop::new("Another transfer is running"));
    };
    interruptible(async {
        let incoming = tempfile::Builder::new()
            .prefix(".incoming.")
            .rand_bytes(6)
            .tempfile_in(storage)?;
        // Read at most 32 MiB plus one byte to detect oversized uploads.
        let copy = incoming.as_file().try_clone()?;
        if !receive(copy, MAX_BYTES + 1, Duration::from_secs(120)).await? {
            return Err(Stop::silent(124));
        }
        let size = incoming.as_file().metadata()?.len();
        if size == 0 || size > MAX_BYTES {
            return Err(Stop::new("Invalid archive size"));
        }
        let actual = sha256(incoming.path())?;
        if actual != expected {
            return Err(Stop::new("Checksum mismatch"));
        }
        // Validate without extracting any files.
        let listed = listing(incoming.path(), PATH, false);
        match code(listed, Some(Duration::from_secs(30))).await? {
            0 => {}
            failed => return Err(Stop::silent(failed)),
        }
        let suffix = incoming.path().to_string_lossy().into_owned();
        let suffix = suffix.rsplit('.').next().unwrap_or_default();
        let name = format!("pve-{}-{suffix}.tar.gz", stamp());
        let stored = storage.join(&name);
        incoming
            .persist(&stored)
            .map_err(|failed| Stop::from(failed.error))?;
        sync_filesystem(&stored)?;

        // Remove older archives only after the new archive is validated and saved.
        let mut names = archives(storage, "pve-")?
            .into_iter()
            .map(|(_, name)| name)
            .collect::<Vec<_>>();
        names.sort_unstable_by(|a, b| b.cmp(a));
        for old in names.iter().skip(KEEP) {
            fs::remove_file(storage.join(old))?;
        }
        println!("Recovery archive stored: {name}");
        println!("SHA256: {actual}");
        Ok(())
    })
    .await
}

fn fail(message: &str) -> Stop {
    Stop::new(format!("PBS recovery receiver: {message}"))
}

/// The name of the account this process runs as.
fn account(uid: u32) -> Option<String> {
    let mut record = MaybeUninit::<libc::passwd>::uninit();
    let mut text = vec![0; 16_384];
    let mut found = std::ptr::null_mut();
    let failed = unsafe {
        libc::getpwuid_r(
            uid,
            record.as_mut_ptr(),
            text.as_mut_ptr(),
            text.len(),
            &mut found,
        )
    };
    if failed != 0 || found.is_null() {
        return None;
    }
    let name = unsafe { CStr::from_ptr((*found).pw_name) };
    name.to_str().ok().map(str::to_owned)
}

/// A real directory at exactly this path, with this owner, group and mode.
fn directory(path: &Path, owner: (u32, u32, u32)) -> Option<bool> {
    let meta = fs::symlink_metadata(path).ok().filter(|m| m.is_dir())?;
    if fs::canonicalize(path).ok().as_deref() != Some(path) {
        return None;
    }
    Some((meta.uid(), meta.gid(), meta.mode() & 0o7777) == owner)
}

pub(super) async fn pbs() -> Step<()> {
    umask_private();
    let home = Path::new("/var/lib/pbs-recovery");
    let storage = &home.join("archives");
    let command = request();
    let (uid, gid) = unsafe { (libc::geteuid(), libc::getegid()) };
    if uid == 0 || account(uid).as_deref() != Some("pbs-recovery") {
        return Err(fail("the dedicated non-root account is required."));
    }
    match directory(home, (0, gid, 0o750)) {
        None => return Err(fail("unexpected receiver home.")),
        Some(false) => return Err(fail("receiver home must be protected by root.")),
        Some(true) => {}
    }
    let Some(owned) = directory(storage, (uid, gid, 0o700)) else {
        return Err(fail("unexpected archive directory."));
    };
    let path = CString::new(storage.as_os_str().as_bytes()).map_err(|_| fail(""))?;
    let usable = unsafe {
        libc::faccessat(
            libc::AT_FDCWD,
            path.as_ptr(),
            libc::W_OK | libc::X_OK,
            libc::AT_EACCESS,
        )
    } == 0;
    if !owned || !usable {
        return Err(fail("invalid archive directory ownership or permissions."));
    }

    // This check only reads. A real transfer is still required to test the storage.
    if command == "check" {
        println!(
            "PBS recovery receiver ready; maximum {MAX_BYTES} bytes; retain {KEEP} archives."
        );
        return Ok(());
    }
    let Some(expected) = expected(&command) else {
        return Err(fail("unsupported command."));
    };
    let lock_path = storage.join(".receive.lock");
    let kind = fs::symlink_metadata(&lock_path).ok();
    if kind.as_ref().is_some_and(|meta| meta.is_symlink()) {
        return Err(fail("invalid receive lock."));
    }
    if kind.is_some_and(|meta| !meta.is_file()) {
        return Err(fail("invalid receive lock type."));
    }
    let Some(_lock) = lock(&lock_path)? else {
        return Err(fail("another transfer is running."));
    };
    interruptible(async {
        let incoming = tempfile::Builder::new()
            .prefix(".incoming.")
            .rand_bytes(8)
            .tempfile_in(storage)?;
        let copy = incoming.as_file().try_clone()?;
        let received = receive(copy, MAX_BYTES + 1, Duration::from_secs(120)).await;
        if !matches!(received, Ok(true)) {
            return Err(fail("transfer timed out or could not be read."));
        }
        let meta = fs::symlink_metadata(incoming.path()).ok();
        let Some(meta) = meta.filter(|meta| meta.is_file()) else {
            return Err(fail("invalid incoming file."));
        };
        if meta.len() == 0 || meta.len() > MAX_BYTES {
            return Err(fail("invalid archive size."));
        }
        let actual = sha256(incoming.path())?;
        if actual != expected {
            return Err(fail("checksum mismatch."));
        }
        let listed = listing(incoming.path(), PATH, true);
        if code(listed, Some(Duration::from_secs(30))).await? != 0 {
            return Err(fail("invalid gzip/tar archive."));
        }

        let suffix = incoming.path().to_string_lossy().into_owned();
        let suffix = suffix.rsplit('.').next().unwrap_or_default();
        let name = format!("pbs-{}-{suffix}.tar.gz", stamp());
        if !generated(&name, "pbs-", 8) {
            return Err(fail("unexpected archive name."));
        }
        let stored = storage.join(&name);
        if fs::symlink_metadata(&stored).is_ok() {
            return Err(fail("archive name collision."));
        }
        if incoming.persist_noclobber(&stored).is_err() {
            return Err(fail("archive commit did not complete."));
        }
        sync_filesystem(&stored)?;
        sync_filesystem(storage)?;

        // Keep this transfer and the two newest earlier archives this receiver named.
        // The modification time decides, because the random part of a name says nothing
        // about the order of transfers within one second. Symlinks are not followed.
        let mut records = archives(storage, "pbs-")?;
        records.sort_unstable_by(|a, b| b.cmp(a));
        let mut retained = 1;
        for (_, previous) in &records {
            let path = storage.join(previous);
            if *previous == name
                || !generated(previous, "pbs-", 8)
                || !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file())
            {
                continue;
            }
            if retained < KEEP {
                retained += 1;
            } else {
                fs::remove_file(&path)?;
            }
        }
        sync_filesystem(storage)?;
        println!("PBS recovery archive stored: {name}");
        println!("SHA256: {actual}");
        println!("Retained generated archives: {retained}");
        Ok(())
    })
    .await
}
