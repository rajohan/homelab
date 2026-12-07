//! Refreshes the recovery data of the Proxmox host, sends it to Sentinel and backs the
//! host up to the backup server.
use super::tools::{
    Step, Stop, code, listing, lock, printed, root_directory, sha256, succeed, tool,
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
    let archive = format!("{EXPORT}/pve-recovery.tar.gz");
    let members = [
        "-czf",
        &archive,
        "-C",
        "/",
        "etc",
        "root/pve-recovery",
        "usr/local/sbin",
        "usr/local/lib/homelab-secrets",
        "var/lib/homelab-secrets",
        "var/lib/vz/snippets",
    ];
    succeed(tool("tar", &members, None), None).await?;
    succeed(listing(Path::new(&archive), None, false), None).await?;
    let checksum = sha256(Path::new(&archive))?;

    // The transfer does not depend on the backup server. A failed transfer does not
    // stop the backup, but the job is reported as failed afterwards.
    let receive = format!("receive {checksum}");
    let mut transfer = tool(
        "ssh",
        &[
            "-T",
            "-i",
            "/root/.ssh/id_ed25519_pve_recovery",
            "-o",
            "IdentitiesOnly=yes",
            "-o",
            "BatchMode=yes",
            "-o",
            "StrictHostKeyChecking=yes",
            "-o",
            "HostKeyAlgorithms=ssh-ed25519",
            "-o",
            "ConnectTimeout=10",
            "-o",
            "ServerAliveInterval=15",
            "-o",
            "ServerAliveCountMax=3",
            "pve-recovery@10.77.10.12",
            &receive,
        ],
        None,
    );
    transfer.stdin(Stdio::from(fs::File::open(&archive)?));
    // A transfer that cannot even start counts as a failed one.
    let transferred = matches!(code(transfer, None).await, Ok(0));
    if transferred {
        println!("PVE recovery transfer completed successfully.");
    } else {
        eprintln!("PVE recovery transfer failed; continuing with PBS backup.");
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
    if !transferred {
        return Err(Stop::new(
            "PBS backup succeeded, but the recovery transfer failed.",
        ));
    }
    println!("PVE backup and recovery transfer completed successfully.");
    Ok(())
}
