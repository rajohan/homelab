//! Sends a small archive of the backup server's configuration to Sentinel. Datastore
//! data is never copied.
use super::tools::{
    Step, Stop, code, interruptible, listing, lock, root_directory, sha256,
    short_hostname, sync_filesystem, tool, umask_private,
};
use std::{
    fs,
    io::{self, Write},
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    process::Stdio,
    time::Duration,
};
use tokio::io::AsyncReadExt;

const PATH: Option<&str> = Some("/usr/sbin:/usr/bin:/sbin:/bin");
const EXPORT: &str = "/var/lib/pbs-recovery-export";
const KEY: &str = "/root/.ssh/id_ed25519_pbs_recovery";
const KNOWN_HOSTS: &str = "/root/.ssh/known_hosts_pbs_recovery";
const MOUNT: &str = r"etc/systemd/system/mnt-datastore-pve\x2dbackups.mount";
const MAX_BYTES: u64 = 33_554_432;

fn fail(message: &str) -> Stop {
    Stop::new(format!("PBS recovery: {message}"))
}

/// What the path itself is. A symlink is not followed.
fn kind(path: &Path) -> Option<fs::Metadata> {
    fs::symlink_metadata(path).ok()
}

fn is_symlink(path: &Path) -> bool {
    kind(path).is_some_and(|meta| meta.is_symlink())
}

/// Nothing, or a regular file.
fn absent_or_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file(),
        Err(error) => error.kind() == io::ErrorKind::NotFound,
    }
}

pub(super) async fn run() -> Step<()> {
    umask_private();
    if unsafe { libc::geteuid() } != 0 || short_hostname()? != "pbs" {
        return Err(fail("run as root on PBS only."));
    }
    if !kind(Path::new("/etc/proxmox-backup")).is_some_and(|meta| meta.is_dir()) {
        return Err(fail("missing PBS configuration directory."));
    }
    if !kind(&Path::new("/").join(MOUNT)).is_some_and(|meta| meta.is_file()) {
        return Err(fail("missing expected datastore mount unit."));
    }
    for file in [KEY, KNOWN_HOSTS] {
        let Some(meta) = kind(Path::new(file)).filter(|m| m.is_file() && m.uid() == 0)
        else {
            return Err(fail("SSH files must be regular, root-owned files."));
        };
        if meta.mode() & 0o022 != 0 {
            return Err(fail("SSH files must not be group/other writable."));
        }
    }
    if fs::metadata(KEY)?.mode() & 0o077 != 0 {
        return Err(fail("the private key must be root-private."));
    }

    let export = Path::new(EXPORT);
    if is_symlink(export) {
        return Err(fail("export directory must not be a symlink."));
    }
    if !export.exists() {
        root_directory(export)?;
    }
    if !export.is_dir() || fs::canonicalize(export).ok().as_deref() != Some(export) {
        return Err(fail("unexpected export directory."));
    }
    let meta = fs::metadata(export)?;
    if (meta.uid(), meta.gid(), meta.mode() & 0o7777) != (0, 0, 0o700) {
        return Err(fail("export directory must be root:root mode0700."));
    }
    let lock_path = export.join(".sender.lock");
    if is_symlink(&lock_path) {
        return Err(fail("invalid sender lock."));
    }
    if !absent_or_file(&lock_path) {
        return Err(fail("invalid sender lock type."));
    }
    let Some(_lock) = lock(&lock_path)? else {
        return Err(fail("another PBS recovery export is running."));
    };
    let archive = export.join("pbs-config.tar.gz");
    if is_symlink(&archive) {
        return Err(fail("latest archive must not be a symlink."));
    }
    if !absent_or_file(&archive) {
        return Err(fail("unexpected latest archive type."));
    }
    interruptible(export_and_send(export, &archive)).await
}

/// Reads what tar prints into `file`. False when tar failed, or printed more than fits.
async fn bounded_archive(file: &mut fs::File) -> io::Result<bool> {
    // Tar does not follow symlinks.
    let members = [
        "--one-file-system",
        "-czf",
        "-",
        "-C",
        "/",
        "--",
        "etc/proxmox-backup",
        MOUNT,
    ];
    let mut tar = tool("tar", &members, PATH);
    let mut child = tar.stdout(Stdio::piped()).spawn()?;
    let mut output = child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?;
    let mut buffer = vec![0; 64 * 1024];
    let mut total = 0;
    loop {
        let len = output.read(&mut buffer).await?;
        if len == 0 {
            break;
        }
        file.write_all(&buffer[..len])?;
        total += len as u64;
        if total > MAX_BYTES {
            return Ok(false);
        }
    }
    Ok(child.wait().await?.success())
}

async fn export_and_send(export: &Path, archive: &Path) -> Step<()> {
    // The file is removed again unless it becomes the latest archive.
    let mut incoming = tempfile::Builder::new()
        .prefix(".incoming.")
        .rand_bytes(8)
        .tempfile_in(export)?;
    // Limit the compressed output as well as the run time.
    let created = tokio::time::timeout(
        Duration::from_secs(60),
        bounded_archive(incoming.as_file_mut()),
    )
    .await;
    if !matches!(created, Ok(Ok(true))) {
        return Err(fail(
            "bounded archive creation failed; the previous local archive is unchanged.",
        ));
    }
    let size = incoming.as_file().metadata()?.len();
    if size == 0 || size > MAX_BYTES {
        return Err(fail("configuration archive exceeds the allowed size."));
    }
    let listed = listing(incoming.path(), PATH, true);
    if code(listed, Some(Duration::from_secs(30))).await? != 0 {
        return Err(fail("archive validation failed."));
    }
    let checksum = sha256(incoming.path())?;
    fs::set_permissions(incoming.path(), fs::Permissions::from_mode(0o600))?;
    incoming
        .persist(archive)
        .map_err(|failed| Stop::from(failed.error))?;
    sync_filesystem(archive)?;

    // Use only the dedicated private key and the explicitly verified host key of
    // Sentinel. The receiver is a forced command of an account that is not root.
    let known_hosts = format!("UserKnownHostsFile={KNOWN_HOSTS}");
    let receive = format!("receive {checksum}");
    let mut transfer = tool(
        "ssh",
        &[
            "-F",
            "/dev/null",
            "-T",
            "-i",
            KEY,
            "-o",
            "IdentityAgent=none",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "PreferredAuthentications=publickey",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            &known_hosts,
            "-o",
            "GlobalKnownHostsFile=/dev/null",
            "-o",
            "UpdateHostKeys=no",
            "-o",
            "HostKeyAlgorithms=ssh-ed25519",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "pbs-recovery@10.77.10.12",
            &receive,
        ],
        PATH,
    );
    transfer.stdin(Stdio::from(fs::File::open(archive)?));
    if code(transfer, Some(Duration::from_secs(180))).await? != 0 {
        return Err(fail(
            "transfer failed; the validated local archive and earlier receiver archives remain available.",
        ));
    }
    println!("PBS recovery transfer completed: {size} bytes; SHA256 {checksum}");
    Ok(())
}
