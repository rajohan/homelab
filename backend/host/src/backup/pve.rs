//! Refreshes the recovery data of the Proxmox host, sends it to Sentinel and backs the
//! host up to the backup server.
use super::tools::{
    Step, Stop, listing, lock, printed, root_directory, send, sha256, succeed, tool,
    umask_private,
};
use std::{fs, path::Path, process::Stdio};

const RECOVERY: &str = "/root/pve-recovery";
const EXPORT: &str = "/var/lib/pve-recovery-export";

/// Writes what a tool prints to a file under the recovery directory.
async fn record(name: &str, args: &[&str], file: &str, errors: bool) -> Step<()> {
    let target = fs::File::create(Path::new(RECOVERY).join(file))?;
    let mut command = tool(name, args, None);
    if errors {
        command.stderr(Stdio::from(target.try_clone()?));
    }
    command.stdout(Stdio::from(target));
    succeed(command, None).await
}

pub(super) async fn run() -> Step<()> {
    umask_private();
    if unsafe { libc::geteuid() } != 0 || crate::short_hostname()? != "pve" {
        return Err(Stop::new("Run as root on the PVE host only"));
    }
    // Prevent overlapping runs.
    let Some(_lock) = lock(Path::new("/run/lock/pve-backup.lock"))? else {
        return Err(Stop::new("Another PVE backup is already running."));
    };
    // Verify the separate configuration and local storage mounts.
    for mount in ["/etc/pve", "/var/lib/vz"] {
        succeed(tool("mountpoint", &["-q", mount], None), None).await?;
    }
    root_directory(Path::new(RECOVERY))?;

    // Create and validate a consistent copy of the configuration database.
    let next = format!("{RECOVERY}/pmxcfs-config.next.db");
    let copy = format!(".backup '{next}'");
    let source = "/var/lib/pve-cluster/config.db";
    succeed(tool("sqlite3", &["-readonly", source, &copy], None), None).await?;
    let check = tool(
        "sqlite3",
        &["-readonly", &next, "PRAGMA integrity_check;"],
        None,
    );
    let result = printed(check).await?;
    if result != "ok" {
        return Err(Stop::new(format!(
            "Configuration database integrity check failed: {result}"
        )));
    }
    fs::rename(&next, format!("{RECOVERY}/pmxcfs-config.db"))?;

    // Refresh the recovery metadata before every backup.
    record("pveversion", &["-v"], "pve-version.txt", false).await?;
    record("proxmox-boot-tool", &["status"], "boot-status.txt", true).await?;
    let columns = "NAME,SIZE,MODEL,FSTYPE,UUID,PARTUUID,MOUNTPOINTS";
    record("lsblk", &["-o", columns], "disks.txt", false).await?;
    record("zpool", &["status", "-P"], "zpool-status.txt", false).await?;
    let pools = ["get", "-r", "all", "rpool", "vault"];
    record("zfs", &pools, "zfs-properties.txt", false).await?;
    let selections = "package-selections.txt";
    record("dpkg", &["--get-selections"], selections, false).await?;
    let now = chrono::Local::now().format("%Y-%m-%dT%H:%M:%S%:z");
    fs::write(format!("{RECOVERY}/generated-at.txt"), format!("{now}\n"))?;

    // Build a fresh recovery archive for Sentinel.
    root_directory(Path::new(EXPORT))?;
    let archive = Path::new(EXPORT).join("pve-recovery.tar.gz");
    let incoming = tempfile::NamedTempFile::new_in(EXPORT)?;
    let mut members = vec![
        "-czf",
        "-",
        "-C",
        "/",
        "etc",
        "root/pve-recovery",
        "usr/local/sbin",
        "var/lib/homelab-secrets",
        "var/lib/vz/snippets",
    ];
    // The old Python helper is absent on a fresh host. Keep any local files
    // still there, without making the retired directory a backup prerequisite.
    let legacy = "usr/local/lib/homelab-secrets";
    match Path::new("/").join(legacy).symlink_metadata() {
        Ok(_) => members.push(legacy),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut tar = tool("tar", &members, None);
    tar.stdout(Stdio::from(incoming.as_file().try_clone()?));
    succeed(tar, None).await?;
    succeed(listing(incoming.path(), None, false), None).await?;
    let checksum = sha256(incoming.path())?;
    incoming.as_file().sync_all()?;
    incoming.persist(&archive).map_err(|failed| failed.error)?;
    fs::File::open(EXPORT)?.sync_all()?;

    // The transfer does not depend on the backup server. A failed transfer does not
    // stop the backup, but the job is reported as failed afterwards.
    let ssh = tool(
        "ssh",
        &["-T", "-i", "/root/.ssh/id_ed25519_pve_recovery"],
        None,
    );
    let transfer = send(ssh, &archive, "pve-recovery", &checksum).await;
    match &transfer {
        Ok(()) => println!("PVE recovery transfer completed successfully."),
        Err(error) => eprintln!(
            "PVE recovery transfer failed: {} Continuing with PBS backup.",
            error.message
        ),
    }

    let mut backup = tool(
        "proxmox-backup-client",
        &[
            "backup",
            "root.pxar:/",
            "pve.pxar:/etc/pve",
            "local.pxar:/var/lib/vz",
            "--backup-type",
            "host",
            "--backup-id",
            "pve",
            "--exclude",
            "/var/lib/pve-cluster/config.db*",
            "--exclude",
            "/var/tmp",
            "--crypt-mode",
            "none",
        ],
        None,
    );
    backup
        .env(
            "PBS_REPOSITORY",
            "pve@pbs!backup@pbs.home.rajohan.no:pve-backups",
        )
        .env("PBS_PASSWORD_FILE", "/etc/proxmox-backup/pve-token");
    succeed(backup, None).await?;
    if transfer.is_err() {
        return Err(Stop::new(
            "PBS backup succeeded, but the recovery transfer failed.",
        ));
    }
    println!("PVE backup and recovery transfer completed successfully.");
    Ok(())
}
