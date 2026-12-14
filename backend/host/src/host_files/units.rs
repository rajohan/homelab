//! Keeps systemd in step with the unit files of a release: enables what the release
//! installs, restarts what may be restarted, and remembers what an operator has to restart.
use super::{Entry, policy};
use crate::{Result, command, software};
use std::{fs, path::Path, time::Duration};

const SYSTEMD: &str = "/etc/systemd/system/";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
/// Units that ran while their files changed: one `UNIT STARTED` line each, where
/// STARTED is the id of that run of the unit and so tells a later restart apart.
const STALE: &str = "/var/lib/homelab-host-files/stale-units";
/// Leads STARTED until systemd has read the new files, followed by the id of the
/// boot: a restart before that still runs the old definition, a reboot does not.
const UNREAD: char = '-';

fn unread() -> Result<String> {
    let boot = fs::read_to_string("/proc/sys/kernel/random/boot_id")?;
    Ok(format!("{UNREAD}{}", boot.trim()))
}
const ENABLEMENT: [&str; 14] = [
    "enabled",
    "enabled-runtime",
    "linked",
    "linked-runtime",
    "alias",
    "masked",
    "masked-runtime",
    "static",
    "indirect",
    "disabled",
    "generated",
    "transient",
    "bad",
    "not-found",
];
const KINDS: [&str; 5] = [".service", ".timer", ".mount", ".socket", ".path"];

/// The unit or template that a file under the systemd directory defines or, as a
/// drop-in, changes.
fn name_of(path: &str) -> Option<&str> {
    let rest = path.strip_prefix(SYSTEMD)?;
    let name = match rest.split_once('/') {
        None => rest,
        Some((directory, file)) if !file.contains('/') => directory.strip_suffix(".d")?,
        Some(_) => return None,
    };
    KINDS
        .iter()
        .any(|kind| name.ends_with(kind))
        .then_some(name)
}

/// The unit that a file defines or changes. A template has no unit of its own.
pub(super) fn unit_of(path: &str) -> Option<&str> {
    name_of(path).filter(|name| !name.contains("@."))
}

/// Whether the path is a unit file or template, not a drop-in.
pub(super) fn defines(path: &str) -> bool {
    name_of(path).is_some_and(|name| path.ends_with(name))
}

/// The whitespace systemd trims from unit file lines.
const BLANK: [char; 4] = [' ', '\t', '\n', '\r'];

/// What of a unit file or drop-in shapes a run of its unit, in order: every setting
/// with its section, lines joined where a backslash continues them, as systemd reads
/// them. Comments, blank lines, the description, `[Install]` and the settings in
/// `IN_PLACE` are left out.
fn startup(body: &[u8]) -> Vec<String> {
    let mut lines = Vec::new();
    let mut continued: Option<String> = None;
    for line in String::from_utf8_lossy(body).lines() {
        // systemd skips a comment wherever it is, also between continued lines.
        if line.trim_start_matches(BLANK).starts_with(['#', ';']) {
            continue;
        }
        let mut line = continued.take().unwrap_or_default() + line;
        // A backslash that is not itself escaped continues the line, as a space.
        if line.chars().fold(false, |escaped, c| !escaped && c == '\\') {
            line.pop();
            line.push(' ');
            continued = Some(line);
        } else {
            lines.push(line);
        }
    }
    lines.extend(continued);
    let mut section = "";
    let mut settings = Vec::new();
    for line in &lines {
        let line = line.trim_matches(BLANK);
        if line.is_empty() {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name;
            continue;
        }
        let setting = match line.split_once('=') {
            Some((key, value)) => (key.trim_matches(BLANK), value.trim_matches(BLANK)),
            None => (line, ""),
        };
        let in_place = match section {
            "Unit" => matches!(setting.0, "Description" | "Documentation"),
            "Service" => policy::IN_PLACE.contains(&setting.0),
            "Install" => true,
            _ => false,
        };
        if !in_place {
            settings.push(format!("[{section}] {}={}", setting.0, setting.1));
        }
    }
    settings
}

/// Whether a unit that runs while its file or drop-in at `path` becomes `body` would
/// start differently from now on. A file that does not exist yet always counts.
pub(super) fn restart_needed(path: &str, body: &[u8]) -> Result<bool> {
    if name_of(path).is_none() {
        return Ok(false);
    }
    match fs::read(path) {
        Ok(old) => Ok(startup(&old) != startup(body)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
    }
}

/// The units that a file defines or changes: its unit or, for a template, the
/// instances systemd has loaded.
pub(super) async fn units_of(path: &str) -> Result<Vec<String>> {
    let Some(name) = name_of(path) else {
        return Ok(Vec::new());
    };
    let Some((prefix, kind)) = name.split_once("@.") else {
        return Ok(vec![name.to_owned()]);
    };
    let pattern = format!("{prefix}@*.{kind}");
    let (status, printed) = command::capture_with_timeout(
        SYSTEMCTL,
        ["list-units", "--all", "--plain", "--no-legend", &pattern],
        false,
        Duration::from_secs(30),
    )
    .await?;
    if !status.success() {
        return Err("host_systemd_unavailable".into());
    }
    let mut instances = Vec::new();
    for line in printed.lines().filter(|line| !line.trim().is_empty()) {
        // A failed unit has a mark in front of its name.
        let unit = line
            .split_whitespace()
            .find(|word| {
                word.strip_prefix(prefix)
                    .is_some_and(|rest| rest.starts_with('@'))
                    && word.ends_with(&format!(".{kind}"))
            })
            .ok_or("host_systemd_unavailable")?;
        instances.push(unit.to_owned());
    }
    Ok(instances)
}

/// What a query printed. systemd answers these with one known word whatever the exit
/// status; anything else means it could not be asked, which must not pass for "inactive".
async fn state(args: &[&str], known: &[&str]) -> Result<String> {
    let (_, printed) =
        command::capture_with_timeout(SYSTEMCTL, args, false, Duration::from_secs(30))
            .await?;
    let printed = printed.trim();
    if !known.contains(&printed) {
        return Err("host_systemd_unavailable".into());
    }
    Ok(printed.to_owned())
}

async fn activity(unit: &str) -> Result<String> {
    const KNOWN: [&str; 7] = [
        "active",
        "reloading",
        "inactive",
        "failed",
        "activating",
        "deactivating",
        "maintenance",
    ];
    state(&["is-active", unit], &KNOWN).await
}

/// Whether the unit runs with the definition systemd had when it was started: active,
/// reloading its configuration, or starting just now.
async fn running(unit: &str) -> Result<bool> {
    Ok(matches!(
        activity(unit).await?.as_str(),
        "active" | "reloading" | "activating"
    ))
}

/// Whether the path is a unit file an operator masked: a link to `/dev/null`.
pub(super) fn masked(path: &str) -> bool {
    defines(path) && fs::read_link(path).is_ok_and(|to| to == Path::new("/dev/null"))
}

/// Stops a retired unit that still runs although an earlier release already removed
/// its file without stopping it.
pub(super) async fn stop(unit: &str) -> Result<()> {
    if running(unit).await? {
        software::run(SYSTEMCTL, &["stop", unit], 120).await?;
    }
    Ok(())
}

/// Clears the failed state an earlier run left on a unit that now has nothing to do.
/// systemd keeps that state until the unit starts again, and a start it skips for an
/// unmet condition does not count.
pub(super) async fn forgive(unit: &str) -> Result<()> {
    if activity(unit).await? == "failed" {
        software::run(SYSTEMCTL, &["reset-failed", unit], 30).await?;
    }
    Ok(())
}

/// Tells one run of a unit from the next: the id systemd gives each invocation,
/// which a unit that is still starting has too and which nothing but a new start changes.
async fn started(unit: &str) -> Result<String> {
    let (status, printed) = command::capture_with_timeout(
        SYSTEMCTL,
        ["show", "--property", "InvocationID", "--value", unit],
        false,
        Duration::from_secs(30),
    )
    .await?;
    let stamp = printed.trim();
    if !status.success() || !homelab_versions::targets::valid_invocation(stamp) {
        return Err("host_systemd_unavailable".into());
    }
    Ok(stamp.to_owned())
}

pub(super) const SECRETS: &str = "homelab-secrets.service";

/// Reload only through the unit's own reload operation. A release says
/// nothing about whether the service has users or work in flight.
pub(super) async fn refresh(unit: &str, waiting: &mut Vec<String>) -> Result<bool> {
    if !running(unit).await? {
        return Ok(false);
    }
    let reload = state(
        &["show", "--property=CanReload", "--value", "--", unit],
        &["yes", "no"],
    )
    .await?;
    if reload == "no" {
        waiting.push(unit.to_owned());
        return Ok(false);
    }
    software::run(SYSTEMCTL, &["reload", "--", unit], 300).await?;
    Ok(true)
}

/// A reload writes new credentials without stopping dependents. An active
/// service may still hold its startup environment until its next invocation.
pub(super) async fn secret_consumers(
    entries: impl Iterator<Item = &'static Entry>,
) -> Result<Vec<String>> {
    let mut consumers = Vec::new();
    for entry in entries {
        if name_of(entry.path).is_none()
            || !String::from_utf8_lossy(entry.body).lines().any(|line| {
                line.trim().strip_prefix("Requires=").is_some_and(|units| {
                    units.split_whitespace().any(|name| name == SECRETS)
                })
            })
        {
            continue;
        }
        consumers.extend(units_of(entry.path).await?);
    }
    Ok(consumers)
}

/// Whether a unit file names a staged unit as something to start along with it.
fn pulls_staged(body: &[u8]) -> bool {
    String::from_utf8_lossy(body).lines().any(|line| {
        ["Wants=", "Requires=", "BindsTo=", "Upholds="]
            .iter()
            .find_map(|key| line.trim().strip_prefix(key))
            .is_some_and(|units| {
                units
                    .split_whitespace()
                    .any(|unit| policy::STAGED.contains(&unit))
            })
    })
}

/// The units of this release that are meant to start at boot, having an `[Install]`
/// section, and that systemd does not start at boot: disabled, enabled until the next
/// boot only, or not written yet. A masked unit is an operator's decision.
pub(super) async fn not_enabled(
    entries: impl Iterator<Item = &'static Entry>,
    host: &str,
) -> Result<Vec<String>> {
    let mut units = Vec::new();
    for entry in entries {
        let Some(name) = name_of(entry.path) else {
            continue;
        };
        let unit = match name.split_once("@.") {
            None => name.to_owned(),
            Some((prefix, kind)) if policy::PER_HOST.contains(&name) => {
                format!("{prefix}@{host}.{kind}")
            }
            Some(_) => continue,
        };
        // Starting a unit starts what it wants, so one that pulls in a staged unit
        // waits for that unit's workflow too.
        if policy::STAGED.contains(&unit.as_str()) || pulls_staged(entry.body) {
            continue;
        }
        let installs = entry
            .body
            .split(|byte| *byte == b'\n')
            .any(|line| line.trim_ascii() == b"[Install]");
        // A drop-in names the unit too, but only the unit file decides this.
        if !installs || !defines(entry.path) {
            continue;
        }
        // A file that is not written yet is one `--apply` will write and enable.
        // Older systemd versions print nothing at all for such a unit.
        if !Path::new(entry.path).try_exists()?
            || matches!(
                state(&["is-enabled", &unit], &ENABLEMENT).await?.as_str(),
                "disabled" | "enabled-runtime" | "not-found"
            )
        {
            units.push(unit);
        }
    }
    Ok(units)
}

/// Enables and starts a unit. One that does not start is left disabled, so the next
/// run tries again instead of finding it enabled and passing it by.
pub(super) async fn enable(unit: &str) -> Result<()> {
    if let Err(e) = software::run(SYSTEMCTL, &["enable", "--now", unit], 120).await {
        let _ = software::run(SYSTEMCTL, &["disable", unit], 120).await;
        return Err(e);
    }
    Ok(())
}

/// Stops a unit whose file a release retired, so it does not keep running from memory.
/// The file stays until this has succeeded.
pub(super) async fn disable(unit: &str) -> Result<()> {
    software::run(SYSTEMCTL, &["disable", "--now", unit], 120).await?;
    Ok(())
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
/// restarted or stopped after systemd read the new files, or that a reboot started,
/// has the new definition.
/// A unit this tool restarts stays listed while it is failed: its restart did not work.
async fn stale() -> Result<Vec<(String, String)>> {
    let mut running = Vec::new();
    for (unit, stamp) in recorded()? {
        // Until systemd has read the new files, a unit that does not run yet can
        // still start with the old ones, so it stays whatever its state.
        let keep = if stamp.starts_with(UNREAD) {
            stamp == unread()?
        } else {
            match activity(&unit).await?.as_str() {
                "active" | "reloading" | "activating" => started(&unit).await? == stamp,
                "failed" => automatic(&unit),
                _ => false,
            }
        };
        if keep {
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

/// Rearming a timer changes its schedule without restarting its service.
fn automatic(unit: &str) -> bool {
    unit.ends_with(".timer")
}

/// Remembers, before their files change, the units they define or change.
pub(super) async fn note(units: &[String]) -> Result<()> {
    let mut running = stale().await?;
    for unit in units {
        match running.iter_mut().find(|(name, _)| name == unit) {
            Some((_, stamp)) => *stamp = unread()?,
            None => running.push((unit.clone(), unread()?)),
        }
    }
    record(&running)
}

/// Once systemd has read the new files: a recorded unit that still runs was started
/// before that, and only a restart from now on gives it the new definition.
pub(super) async fn read() -> Result<()> {
    let mut running = Vec::new();
    for (unit, stamp) in stale().await? {
        if !stamp.starts_with(UNREAD) {
            running.push((unit, stamp));
        } else if self::running(&unit).await? {
            let stamp = started(&unit).await?;
            running.push((unit, stamp));
        }
    }
    record(&running)
}

/// The units that wait for an operator to restart them, each with the id of the run
/// that waits once systemd has read the new files: a restart before that keeps the old.
pub(super) async fn waiting() -> Result<Vec<(String, Option<String>)>> {
    let mut waiting = Vec::new();
    for (unit, stamp) in stale().await? {
        let read = !stamp.starts_with(UNREAD);
        // One that systemd has not read the files of yet waits only if it runs.
        if !automatic(&unit) && (read || running(&unit).await?) {
            waiting.push((unit, read.then_some(stamp)));
        }
    }
    Ok(waiting)
}

/// Restarts a unit. One that is restarted without asking must run afterwards; one an
/// operator restarts may also have finished, as a oneshot does.
async fn restarted(unit: &str, lasting: bool) -> Result<()> {
    software::run(SYSTEMCTL, &["restart", unit], 300).await?;
    let state = activity(unit).await?;
    if state == "failed" || (lasting && state != "active") {
        return Err("host_unit_not_active".into());
    }
    Ok(())
}

/// Rearm timers once systemd has read the new files. Keep failures for retry.
pub(super) async fn settle() -> Result<(Vec<String>, Vec<String>)> {
    let mut kept = Vec::new();
    let mut done = Vec::new();
    let mut failed = Vec::new();
    for (unit, stamp) in stale().await? {
        if !automatic(&unit) {
            kept.push((unit, stamp));
        } else if restarted(&unit, true).await.is_ok() {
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
    if !waiting().await?.iter().any(|(name, _)| name == unit) {
        return Err("host_unit_not_waiting".into());
    }
    restarted(unit, false).await?;
    let mut running = stale().await?;
    running.retain(|(name, _)| name != unit);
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
