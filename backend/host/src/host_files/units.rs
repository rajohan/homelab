//! Keeps systemd in step with the unit files of a release: enables what the release
//! installs, restarts what may be restarted, and remembers what an operator has to restart.
use super::{Entry, policy};
use crate::{Result, command, software};
use std::{fs, path::Path, time::Duration};

const SYSTEMD: &str = "/etc/systemd/system/";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
/// Units that ran while their files changed: one `UNIT STARTED` line each, where
/// STARTED is when the unit became active and so tells a later restart apart.
const STALE: &str = "/var/lib/homelab-host-files/stale-units";
const KINDS: [&str; 5] = [".service", ".timer", ".mount", ".socket", ".path"];

/// The unit that a file under the systemd directory defines or, as a drop-in, changes.
/// A template has no unit of its own.
pub(super) fn unit_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(SYSTEMD)?;
    let name = match rest.split_once('/') {
        None => rest,
        Some((directory, file)) if !file.contains('/') => directory.strip_suffix(".d")?,
        Some(_) => return None,
    };
    (KINDS.iter().any(|kind| name.ends_with(kind)) && !name.contains("@."))
        .then_some(name)
}

async fn systemctl(args: &[&str]) -> Result<String> {
    let (_, printed) =
        command::capture_with_timeout(SYSTEMCTL, args, false, Duration::from_secs(30))
            .await?;
    Ok(printed.trim().to_owned())
}

async fn active(unit: &str) -> Result<bool> {
    Ok(systemctl(&["is-active", unit]).await? == "active")
}

/// When the unit last became active. A restart changes it.
async fn started(unit: &str) -> Result<String> {
    systemctl(&[
        "show",
        "--property",
        "ActiveEnterTimestampMonotonic",
        "--value",
        unit,
    ])
    .await
}

/// The units of this release that are meant to start at boot, having an `[Install]`
/// section, and that systemd has left disabled. A masked unit is an operator's decision.
pub(super) async fn not_enabled(
    entries: impl Iterator<Item = &'static Entry>,
) -> Result<Vec<&'static str>> {
    let mut units = Vec::new();
    for entry in entries {
        let Some(unit) = unit_of(entry.path) else {
            continue;
        };
        let installs = entry
            .body
            .split(|byte| *byte == b'\n')
            .any(|line| line.trim_ascii() == b"[Install]");
        // A drop-in names the unit too, but only the unit file decides this.
        if installs
            && entry.path.len() == SYSTEMD.len() + unit.len()
            && systemctl(&["is-enabled", unit]).await? == "disabled"
        {
            units.push(unit);
        }
    }
    Ok(units)
}

pub(super) async fn enable(unit: &str) -> Result<()> {
    software::run(SYSTEMCTL, &["enable", "--now", unit], 120).await?;
    Ok(())
}

/// Stops a unit whose file a release retired, so it does not keep running from memory.
pub(super) async fn disable(unit: &str) {
    let _ = software::run(SYSTEMCTL, &["disable", "--now", unit], 120).await;
}

fn recorded() -> Result<Vec<(String, String)>> {
    let listed = match fs::read_to_string(STALE) {
        Ok(listed) => listed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    Ok(listed
        .lines()
        .filter_map(|line| line.split_once(' '))
        .map(|(unit, stamp)| (unit.to_owned(), stamp.to_owned()))
        .collect())
}

/// The units that still run as they did before their files changed. One that was
/// restarted or stopped since then, or that a reboot started, has the new definition.
async fn stale() -> Result<Vec<(String, String)>> {
    let mut running = Vec::new();
    for (unit, stamp) in recorded()? {
        if active(&unit).await? && started(&unit).await? == stamp {
            running.push((unit, stamp));
        }
    }
    Ok(running)
}

fn record(running: &[(String, String)]) -> Result<()> {
    let path = Path::new(STALE);
    if running.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let body = running
        .iter()
        .map(|(unit, stamp)| format!("{unit} {stamp}\n"))
        .collect::<String>();
    super::write::replace(path, body.as_bytes())
}

/// Whether the unit is restarted without an operator. Restarting a timer only re-arms it.
fn automatic(unit: &str) -> bool {
    unit.ends_with(".timer") || policy::RESTART.contains(&unit)
}

/// Remembers, before their files change, which of these units run and since when.
pub(super) async fn note(units: &[&str]) -> Result<()> {
    let mut running = stale().await?;
    for &unit in units {
        if !running.iter().any(|(name, _)| name == unit) && active(unit).await? {
            running.push((unit.to_owned(), started(unit).await?));
        }
    }
    record(&running)
}

/// The units that wait for an operator to restart them.
pub(super) async fn waiting() -> Result<Vec<String>> {
    Ok(stale()
        .await?
        .into_iter()
        .map(|(unit, _)| unit)
        .filter(|unit| !automatic(unit))
        .collect())
}

async fn restarted(unit: &str) -> Result<()> {
    software::run(SYSTEMCTL, &["restart", unit], 300).await?;
    if !active(unit).await? {
        return Err("host_unit_not_active".into());
    }
    Ok(())
}

/// Restarts, once systemd has read the new files, the units that may be restarted
/// without asking. Returns those and the ones that did not come back, which stay
/// recorded for the next run.
pub(super) async fn settle() -> Result<(Vec<String>, Vec<String>)> {
    let mut kept = Vec::new();
    let mut done = Vec::new();
    let mut failed = Vec::new();
    for (unit, stamp) in stale().await? {
        if !automatic(&unit) {
            kept.push((unit, stamp));
        } else if restarted(&unit).await.is_ok() {
            done.push(unit);
        } else {
            failed.push(unit.clone());
            kept.push((unit, stamp));
        }
    }
    record(&kept)?;
    Ok((done, failed))
}

/// Restarts a unit that waits for an operator, and only such a unit.
pub(super) async fn restart(unit: &str) -> Result<()> {
    let mut running = stale().await?;
    let Some(index) = running.iter().position(|(name, _)| name == unit) else {
        return Err("host_unit_not_waiting".into());
    };
    restarted(unit).await?;
    running.remove(index);
    record(&running)
}

fn exists(account: &str) -> Result<bool> {
    Ok(fs::read_to_string("/etc/passwd")?
        .lines()
        .any(|line| line.split(':').next() == Some(account)))
}

/// The accounts no release uses any more that this host still has.
pub(super) fn retired_accounts(host: &str) -> Result<Vec<&'static str>> {
    let mut found = Vec::new();
    for account in policy::RETIRED_ACCOUNTS {
        if account.hosts.contains(&host) && exists(account.name)? {
            found.push(account.name);
        }
    }
    Ok(found)
}

/// Removes a retired account with its home directory. An account that still runs
/// something is left alone.
pub(super) async fn retire_account(host: &str, name: &str) -> Result<()> {
    let account = policy::RETIRED_ACCOUNTS
        .iter()
        .find(|account| account.name == name && account.hosts.contains(&host))
        .ok_or("host_account_not_retired")?;
    if !exists(account.name)? {
        return Err("host_account_missing".into());
    }
    let (running, _) =
        command::capture("/usr/bin/pgrep", ["-u", account.name], false).await?;
    if running.success() {
        return Err("host_account_in_use".into());
    }
    software::run("/usr/sbin/userdel", &["--remove", account.name], 120).await?;
    if exists(account.name)? {
        return Err("host_account_not_removed".into());
    }
    if let Some(parent) = account.parent {
        // Fails, as intended, when something else still lives there.
        let _ = fs::remove_dir(parent);
    }
    Ok(())
}
