//! Backup and recovery jobs of the Proxmox host, the backup server, Sentinel and Nextcloud.
pub(crate) mod control;
#[cfg(unix)]
mod nextcloud;
#[cfg(unix)]
mod pbs;
#[cfg(unix)]
mod pve;
#[cfg(unix)]
mod receive;
pub(crate) mod targets;
#[cfg(unix)]
mod tools;
#[cfg(unix)]
mod vzdump;

use crate::Result;

/// A PBS pause outlives the process that prepared it.
pub(crate) const NEXTCLOUD_PAUSE: &str = "/var/lib/nextcloud-backup/state.json";

/// Decompress the entire dump without connecting to a database or retaining SQL.
pub(crate) const ARCHIVE_READ_FLAGS: [&str; 2] = ["--exit-on-error", "--file=/dev/null"];

pub(crate) const VERBS: [&str; 6] = [
    "nextcloud-backup",
    "pbs-recovery",
    "pve-backup",
    "receive-pbs-recovery",
    "receive-pve-recovery",
    "vzdump-hook",
];

#[cfg(unix)]
pub(crate) async fn run(verb: &str, options: &[String]) -> Result<()> {
    let outcome = match (verb, options) {
        ("pve-backup", []) => pve::run().await,
        ("pbs-recovery", []) => pbs::run().await,
        ("receive-pbs-recovery", []) => receive::run("pbs", 8).await,
        ("receive-pve-recovery", []) => receive::run("pve", 6).await,
        ("nextcloud-backup", [mode]) => nextcloud::run(mode).await,
        ("vzdump-hook", [phase, rest @ ..]) => vzdump::run(phase, rest).await,
        _ => return Err("invalid_backup_arguments".into()),
    };
    if let Err(stop) = outcome {
        if !stop.message.is_empty() {
            eprintln!("{}", stop.message);
        }
        // A read of standard input that ran out of time may still be blocked in its
        // thread, and the runtime would wait for it.
        std::process::exit(stop.code);
    }
    Ok(())
}

#[cfg(not(unix))]
pub(crate) async fn run(_: &str, _: &[String]) -> Result<()> {
    Err("backup_requires_linux".into())
}
