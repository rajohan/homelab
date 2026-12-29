use super::{Entry, Rollout, bootstrap, table, units};
use crate::{Result, command, software};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};
use tempfile::NamedTempFile;

mod nginx;
#[cfg(target_os = "linux")]
mod paired;

const PREVIOUS: &str = "/var/backups/homelab-host-files";
/// Units whose configuration was replaced but whose reload has not succeeded yet.
const PENDING: &str = "/var/lib/homelab-host-files/pending-reload";
/// Present while systemd still has to re-read its units.
const DAEMON: &str = "/var/lib/homelab-host-files/daemon-reload";
/// Present from the start of an `--apply` until it has succeeded.
const UNFINISHED: &str = "/var/lib/homelab-host-files/apply-pending";
/// Retries `--apply` for as long as `UNFINISHED` exists.
const RETRY: &str = "homelab-host-files.timer";
/// The service the timer starts. Once nothing is unfinished its condition keeps it from
/// starting, so a failure of its last run would stay on the host.
const RETRY_SERVICE: &str = "homelab-host-files.service";
/// The retry service and timer.
const RETRY_UNITS: &str = "/etc/systemd/system/homelab-host-files.";
const SIGNINS_LINK: &str = "/etc/crowdsec/scenarios/http-generic-bf.yaml";

fn pending(host: &str) -> Result<Vec<&'static str>> {
    let listed = match fs::read_to_string(PENDING) {
        Ok(listed) => listed,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.into()),
    };
    // Only units this release reloads count, whatever the file says.
    let mut units = Vec::new();
    for entry in table::FILES {
        if entry.hosts.contains(&host)
            && let Rollout::Checked { unit, .. } = entry.rollout
            && listed.lines().any(|line| line == unit)
            && !units.contains(&unit)
        {
            units.push(unit);
        }
    }
    Ok(units)
}

fn set_pending(units: &[&str]) -> Result<()> {
    let path = Path::new(PENDING);
    if units.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
            _ => Ok(()),
        };
    }
    let body = units.join("\n") + "\n";
    persist(stage(path, body.as_bytes(), 0o600, 0, true)?, path)
}

/// Writes a state file of this tool.
pub(super) fn replace(path: &Path, body: &[u8]) -> Result<()> {
    persist(stage(path, body, 0o600, 0, true)?, path)
}

/// One writer at a time: an apply, a guarded apply, a restore, a restart or a removal.
fn lock() -> Result<fs::File> {
    let state = Path::new(UNFINISHED).parent().ok_or("host_file_path")?;
    fs::create_dir_all(state)?;
    let lock = fs::File::open(state)?;
    lock.lock()?;
    Ok(lock)
}

fn matches(entry: &Entry, gid: Option<u32>) -> Result<bool> {
    match fs::symlink_metadata(entry.path) {
        Ok(found) if found.is_file() => Ok(found.permissions().mode() & 0o7777
            == entry.mode
            && found.uid() == 0
            && found.gid() == gid.ok_or("host_file_group_missing")?
            && fs::read(entry.path)? == entry.body),
        // An operator masked this unit, and it stays masked.
        Ok(_) if units::masked(entry.path) => Ok(true),
        Ok(_) => Err("host_file_not_regular".into()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.into()),
    }
}

/// Writes the content beside its destination, with the destination's extension so a
/// validator that goes by file name accepts it.
fn stage(
    path: &Path,
    body: &[u8],
    mode: u32,
    gid: u32,
    create: bool,
) -> Result<NamedTempFile> {
    let parent = path.parent().ok_or("host_file_path")?;
    if create {
        fs::create_dir_all(parent)?;
    }
    let suffix = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{e}"))
        .unwrap_or_default();
    let mut temp = tempfile::Builder::new()
        .prefix(".host-file-")
        .suffix(&suffix)
        .tempfile_in(parent)?;
    temp.write_all(body)?;
    std::os::unix::fs::fchown(temp.as_file(), Some(0), Some(gid))?;
    temp.as_file()
        .set_permissions(fs::Permissions::from_mode(mode))?;
    temp.as_file().sync_all()?;
    Ok(temp)
}

fn persist(temp: NamedTempFile, path: &Path) -> Result<()> {
    temp.persist(path)?;
    fs::File::open(path.parent().ok_or("host_file_path")?)?.sync_all()?;
    Ok(())
}

/// CrowdSec recognises a Hub item by both the digest and the installed link into
/// the Hub. A local rule with the same name must never be silently replaced.
fn hub_link_missing(apply: bool) -> Result<bool> {
    let (rule, link) = (Path::new(table::HUB_SIGNINS), Path::new(SIGNINS_LINK));
    if apply {
        rooted(rule)?;
        rooted(link)?;
    }
    match fs::read_link(link) {
        Ok(target) if target == rule => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        _ if !apply => Ok(true),
        _ => Err("crowdsec_hub_link_conflict".into()),
    }
}

async fn accepted(check: &[&str], staged: &Path) -> Result<bool> {
    let Some((program, args)) = check.split_first() else {
        return Ok(true);
    };
    let staged = staged.to_str().ok_or("host_file_path")?;
    let args = args.iter().map(|arg| arg.replace("{}", staged));
    let (status, _) =
        command::capture_with_timeout(program, args, true, Duration::from_secs(120))
            .await?;
    Ok(status.success())
}

pub(super) enum Mode {
    Report,
    Apply,
    Retry,
    Bootstrap,
}

/// Reports the files that differ from this release and optionally replaces them.
/// Guarded files are only reported. A file that waits for a group or for its validator
/// program is passed over; the run then ends as failed and the retry timer repeats it.
/// `rebuilding` is for a host that is still being built: such files and the units that
/// cannot start yet are listed instead, and the run succeeds with the marker left.
pub(super) async fn sync(mode: Mode) -> Result<Value> {
    let apply = !matches!(mode, Mode::Report);
    let rebuilding = matches!(mode, Mode::Bootstrap);
    let host = crate::short_hostname()?;
    // A host this release has no files for is a new or renamed one, not an up-to-date one.
    if !table::FILES
        .iter()
        .any(|e| e.hosts.contains(&host.as_str()))
    {
        return Err("host_files_unknown_host".into());
    }
    let _lock = if apply {
        // A run that finishes must not clear the marker of one still going.
        let lock = lock()?;
        let marker = Path::new(UNFINISHED);
        // systemd checks the marker before starting the service. A successful
        // installer may have removed it while this retry waited for the lock.
        if matches!(mode, Mode::Retry) && !marker.try_exists()? {
            return Ok(json!({"applied":false,"applyPending":false}));
        }
        persist(stage(marker, b"", 0o600, 0, true)?, marker)?;
        Some(lock)
    } else {
        None
    };
    // Compare everything first, so an unexpected path stops the run before any file is written.
    let groups = bootstrap::group_ids()?;
    let mut stale = Vec::new();
    let mut guarded = Vec::new();
    let mut waiting = Vec::new();
    let enable_signins = host == "edge" && hub_link_missing(apply)?;
    let proxy = if host == "main" {
        Some(nginx::inspect(apply, &mut waiting)?)
    } else {
        None
    };
    for entry in table::FILES
        .iter()
        .filter(|e| e.hosts.contains(&host.as_str()))
    {
        let gid = groups.get(entry.group).copied();
        if apply && gid.is_none() {
            waiting
                .push(json!({"path":entry.path,"needs":format!("group {}",entry.group)}));
            continue;
        }
        let checked_site =
            matches!(entry.path, table::COMPUTER_SITE | table::COMPUTER_PEERS);
        if checked_site && matches!(proxy, Some(nginx::Site::Waiting)) {
            continue;
        }
        let link_missing = (entry.path == table::COMPUTER_SITE
            && matches!(proxy, Some(nginx::Site::Missing)))
            || (entry.path == table::HUB_SIGNINS && enable_signins);
        if matches(entry, gid)? && !link_missing {
            continue;
        }
        // Matching files and guarded changes do not need their validator here.
        if apply
            && let Rollout::Checked { check, .. } = entry.rollout
            && let Some(program) = check.first()
            && !Path::new(program).try_exists()?
        {
            waiting.push(json!({"path":entry.path,"needs":format!("program {program}")}));
            continue;
        }
        match entry.rollout {
            Rollout::Guarded { .. } => guarded.push(entry.path),
            _ => stale.push(entry),
        }
    }
    let changed = stale.iter().map(|e| e.path).collect::<Vec<_>>();
    let missing = changed
        .iter()
        .chain(&guarded)
        .copied()
        .filter(|path| fs::symlink_metadata(path).is_err())
        .collect::<Vec<_>>();
    let mut removed = Vec::new();
    // Retired unit files that an earlier release removed without stopping the unit.
    let mut gone = Vec::new();
    for (path, hosts) in table::RETIRED {
        if !hosts.contains(&host.as_str()) {
            continue;
        }
        match fs::symlink_metadata(path) {
            // Only a file or link can be removed, and that is known before anything is written.
            Ok(found) if found.is_dir() => return Err("host_file_not_regular".into()),
            Ok(_) => removed.push(*path),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if apply && units::defines(path) {
                    gone.extend(units::units_of(path).await?);
                }
            }
            Err(e) => return Err(e.into()),
        }
    }
    let daemon = apply
        && (Path::new(DAEMON).try_exists()?
            || changed
                .iter()
                .chain(&removed)
                .any(|path| path.starts_with("/etc/systemd/system/")));
    let mut retiring = Vec::new();
    // A reload that failed last time is tried again, even when no file differs now.
    let mut units = if apply { pending(&host)? } else { Vec::new() };
    if apply {
        // The retry timer is written and enabled before anything is validated, so a
        // failure below is retried even on a host that gets these units for the first time.
        let (retry, stale): (Vec<_>, Vec<_>) = stale
            .into_iter()
            .partition(|e| e.path.starts_with(RETRY_UNITS));
        if !retry.is_empty() {
            // Before these are replaced too: a run that stops right after still has
            // their timer recorded, and the next one re-arms it.
            let mut units = Vec::new();
            for entry in &retry {
                if units::restart_needed(entry.path, entry.body)? {
                    units.extend(units::units_of(entry.path).await?);
                }
            }
            units::note(&units).await?;
            let marker = Path::new(DAEMON);
            persist(stage(marker, b"", 0o600, 0, true)?, marker)?;
        }
        for entry in &retry {
            let path = Path::new(entry.path);
            let temp = stage(path, entry.body, entry.mode, groups[entry.group], true)?;
            persist(temp, path)?;
        }
        if table::FILES
            .iter()
            .any(|e| e.hosts.contains(&host.as_str()) && e.path.ends_with(RETRY))
        {
            if !retry.is_empty() {
                software::run("/usr/bin/systemctl", &["daemon-reload"], 120).await?;
            }
            software::run("/usr/bin/systemctl", &["enable", "--now", RETRY], 120).await?;
        }
        // Stage and validate every other file before the first one is replaced.
        let mut staged = Vec::new();
        let mut checked_nginx = false;
        for entry in &stale {
            let temp = stage(
                Path::new(entry.path),
                entry.body,
                entry.mode,
                groups[entry.group],
                true,
            )?;
            if let Rollout::Checked { check, unit } = entry.rollout {
                if unit == "nginx.service" {
                    if !checked_nginx {
                        nginx::validate(check).await?;
                        checked_nginx = true;
                    }
                } else if !accepted(check, temp.path()).await? {
                    return Err(format!("host_file_rejected: {}", entry.path).into());
                }
                if !units.contains(&unit) {
                    units.push(unit);
                }
            }
            staged.push((temp, entry.path));
        }
        // Recorded before the files change, so an interrupted run still reloads next time.
        set_pending(&units)?;
        // A retired unit file is handled below: its units are stopped, not restarted.
        // Timers and other triggers come first, so none starts a unit already stopped.
        for path in removed.iter().filter(|path| units::defines(path)) {
            retiring.extend(units::units_of(path).await?);
        }
        retiring.sort_by_key(|unit| unit.ends_with(".service"));
        // A unit file that changes nothing a running unit started with leaves it current.
        let mut replaced = Vec::new();
        for entry in &stale {
            if units::restart_needed(entry.path, entry.body)? {
                replaced.push(entry.path);
            }
        }
        let mut touched = Vec::new();
        for path in replaced.iter().chain(&removed) {
            for unit in units::units_of(path).await? {
                if !touched.contains(&unit) && !retiring.contains(&unit) {
                    touched.push(unit);
                }
            }
        }
        units::note(&touched).await?;
        if daemon {
            let marker = Path::new(DAEMON);
            persist(stage(marker, b"", 0o600, 0, true)?, marker)?;
        }
        for (temp, path) in staged {
            persist(temp, Path::new(path))?;
        }
        if enable_signins {
            std::os::unix::fs::symlink(table::HUB_SIGNINS, SIGNINS_LINK)?;
            fs::File::open("/etc/crowdsec/scenarios")?.sync_all()?;
        }
        match proxy {
            Some(nginx::Site::Waiting) if units.contains(&"nginx.service") => {
                return Err("computer_proxy_reload_waiting".into());
            }
            Some(nginx::Site::Waiting) | None => {}
            Some(site) => nginx::verify(site).await?,
        }
    }
    if apply {
        // The files stay until every unit they define is stopped.
        for unit in &retiring {
            units::disable(unit).await?;
        }
        for unit in &gone {
            units::stop(unit).await?;
        }
        for path in &removed {
            fs::remove_file(path)?;
            // A drop-in directory goes too once it is empty.
            if let Some(parent) = Path::new(path).parent()
                && parent.extension().is_some_and(|e| e == "d")
            {
                let _ = fs::remove_dir(parent);
            }
        }
    }
    if daemon {
        reload().await?;
    }
    let entries = || {
        table::FILES
            .iter()
            .filter(|e| e.hosts.contains(&host.as_str()))
    };
    let mut failed = Vec::new();
    // A unit that is new to this host starts now and at every boot.
    let disabled = units::not_enabled(entries(), &host).await?;
    let mut enabled = Vec::new();
    let mut idle = Vec::new();
    if apply {
        for unit in &disabled {
            // systemctl --now would otherwise block on an absent storage device
            // on every bootstrap pass. Leave the unit disabled and name the disk.
            if unit.ends_with(".mount")
                && let Some(entry) =
                    entries().find(|e| units::unit_of(e.path) == Some(unit.as_str()))
                && let Some(device) = super::plan::mount_device(entry)
                && !Path::new(device).try_exists()?
            {
                waiting
                    .push(json!({"path":entry.path,"needs":format!("device {device}")}));
                idle.push(unit.as_str());
                continue;
            }
            match units::enable(unit).await {
                Ok(()) => enabled.push(unit.as_str()),
                Err(_) if rebuilding => idle.push(unit.as_str()),
                Err(_) => failed.push(unit.as_str()),
            }
        }
    }
    let mut restarted = Vec::new();
    let mut reloaded = Vec::new();
    if apply {
        // Keep failed reloads pending. Never fall back to a restart.
        units.sort_by_key(|unit| *unit != units::SECRETS);
        let mut unloaded = Vec::new();
        let mut deferred = Vec::new();
        for unit in units {
            match units::refresh(unit, &mut deferred).await {
                Ok(true) => {
                    reloaded.push(unit);
                    if unit == units::SECRETS {
                        deferred.extend(units::secret_consumers(entries()).await?);
                    }
                }
                Ok(false) => {}
                Err(_) => unloaded.push(unit),
            }
        }
        if !deferred.is_empty() {
            units::note(&deferred).await?;
            units::read().await?;
        }
        set_pending(&unloaded)?;
        failed.extend(unloaded);
        let (done, stuck) = units::settle().await?;
        restarted = done;
        if !stuck.is_empty() {
            return Err(format!("host_file_unit_failed: {}", stuck.join(" ")).into());
        }
    }
    #[cfg(target_os = "linux")]
    if apply {
        paired::restore(&host, rebuilding, &mut waiting).await?;
    }
    // Named before a unit that did not start: such a unit usually lacks the program or
    // the file that is still waited for, and that is what an operator has to bring.
    if !rebuilding && !waiting.is_empty() {
        let paths = waiting
            .iter()
            .filter_map(|w| w["path"].as_str())
            .collect::<Vec<_>>();
        return Err(format!("host_files_waiting: {}", paths.join(" ")).into());
    }
    if !failed.is_empty() {
        return Err(format!("host_file_unit_failed: {}", failed.join(" ")).into());
    }
    // Before the marker goes: a run that cannot report is one the timer repeats.
    let manual = units::waiting().await?;
    let accounts = units::retired_accounts(&host)?;
    if apply && waiting.is_empty() && idle.is_empty() {
        remove(Path::new(UNFINISHED))?;
        units::forgive(RETRY_SERVICE).await?;
    }
    // The guarded files `--restore` has something to put back for.
    let mut restorable = Vec::new();
    for entry in entries() {
        if matches!(entry.rollout, Rollout::Guarded { .. })
            && (previous(entry.path).try_exists()? || absent(entry.path).try_exists()?)
        {
            restorable.push(entry.path);
        }
    }
    let mut report = json!({
        "host": host,
        "toolVersion": env!("CARGO_PKG_VERSION"),
        "catalog": super::catalog(&host),
        "managedFiles": entries().count(),
        "externalInputsPresent": bootstrap::missing(super::plan::external_paths(&host)).ok().map(|missing|missing.is_empty()),
        "runtimeSecretsPresent": crate::secrets::runtime_present(),
        "applied": apply,
        "applyPending": Path::new(UNFINISHED).try_exists()?,
        "changed": changed,
        "removed": removed,
        "guarded": guarded,
        "missing": missing,
        "restorable": restorable,
        "reloaded": reloaded,
        "notEnabled": if apply { &[] } else { disabled.as_slice() },
        "enabled": enabled,
        "restarted": restarted,
        "restartRequired": manual.iter().map(|(unit, _)| unit).collect::<Vec<_>>(),
        // The run that waits, so that a restart from elsewhere can tell it from a later one.
        "restartInvocations": manual
            .iter()
            .filter_map(|(unit, run)| Some((unit, run.as_ref()?)))
            .collect::<BTreeMap<_, _>>(),
        "retiredAccounts": accounts,
    });
    if rebuilding {
        report["waiting"] = json!(waiting);
        report["notStarted"] = json!(idle);
    }
    Ok(report)
}

/// Has systemd read the unit files as they are now.
async fn reload() -> Result<()> {
    software::run("/usr/bin/systemctl", &["daemon-reload"], 120).await?;
    // The marker goes last, so a run that stops here reloads and stamps again.
    units::read().await?;
    remove(Path::new(DAEMON))
}

/// Before a guarded drop-in becomes `body`, or goes: its unit, if it runs and would start
/// differently, then waits for a restart, and systemd reads the file before that restart
/// or at the next `--apply`.
async fn stale_unit(path: &str, body: Option<&[u8]>) -> Result<()> {
    let units = units::units_of(path).await?;
    if units.is_empty() && !units::defines(path) {
        return Ok(());
    }
    if body.map_or(Ok(true), |body| units::restart_needed(path, body))? {
        units::note(&units).await?;
    }
    replace(Path::new(DAEMON), b"")
}

/// Restarts a unit that kept running with its old files.
pub(super) async fn restart(unit: &str) -> Result<Value> {
    let _lock = lock()?;
    if Path::new(DAEMON).try_exists()? {
        reload().await?;
    }
    units::restart(unit).await?;
    Ok(json!({"unit":unit,"restarted":true}))
}

/// Has systemd read the unit files that changed, so that a restart by something else,
/// such as a restart plan of the dashboard, starts the unit with them.
pub(super) async fn reloaded() -> Result<Value> {
    let _lock = lock()?;
    if Path::new(DAEMON).try_exists()? {
        reload().await?;
    }
    Ok(json!({"reloaded":true}))
}

/// Removes an account, with its home directory, that no release uses any more.
pub(super) async fn retire_account(name: &str) -> Result<Value> {
    let _lock = lock()?;
    units::retire_account(&crate::short_hostname()?, name).await?;
    Ok(json!({"account":name,"removed":true}))
}

fn guarded_entry(path: &str) -> Result<(&'static Entry, &'static [&'static str])> {
    let host = crate::short_hostname()?;
    table::FILES
        .iter()
        .find_map(|entry| match entry.rollout {
            Rollout::Guarded { check }
                if entry.path == path && entry.hosts.contains(&host.as_str()) =>
            {
                Some((entry, check))
            }
            _ => None,
        })
        .ok_or_else(|| "host_file_not_guarded".into())
}

fn previous(path: &str) -> PathBuf {
    Path::new(PREVIOUS).join(path.trim_start_matches('/').replace('/', "__"))
}

/// Marks that the file did not exist before it was applied.
fn absent(path: &str) -> PathBuf {
    let mut name = previous(path).into_os_string();
    name.push(".absent");
    name.into()
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(()),
    }
}

/// A guarded file is written as root on request, so only root may be able to move
/// what its path leads to: every directory above it that exists is a real directory,
/// owned by root and writable by root alone.
fn rooted(path: &Path) -> Result<()> {
    for directory in path.ancestors().skip(1) {
        match fs::symlink_metadata(directory) {
            Ok(found)
                if found.is_dir()
                    && found.uid() == 0
                    && found.permissions().mode() & 0o022 == 0 => {}
            Ok(_) => return Err("host_file_path_untrusted".into()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// The saved file can belong to the original user. Both it and the marker
/// for an originally absent file rely on a private, root-owned directory.
fn vault(create: bool) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    let path = Path::new(PREVIOUS);
    rooted(path)?;
    if create {
        fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)?;
    }
    let dir = fs::symlink_metadata(path)?;
    if !dir.is_dir() || dir.uid() != 0 || dir.mode() & 0o077 != 0 {
        return Err("host_file_previous_invalid".into());
    }
    Ok(())
}

/// Replaces one guarded file and keeps what was there. Nothing is reloaded: the operator
/// decides when the service reads the new file.
pub(super) async fn guarded(path: &str) -> Result<Value> {
    let (entry, check) = guarded_entry(path)?;
    // Held from the comparison on, so a second apply cannot replace the kept copy
    // with the release's own content.
    let _lock = lock()?;
    rooted(Path::new(entry.path))?;
    let gid = bootstrap::group_ids()?
        .get(entry.group)
        .copied()
        .ok_or("host_file_group_missing")?;
    if matches(entry, Some(gid))? {
        return Ok(json!({"path":path,"changed":false}));
    }
    let target = Path::new(entry.path);
    // A rebuilt host may not have the directory yet.
    let temp = stage(target, entry.body, entry.mode, gid, true)?;
    if !accepted(check, temp.path()).await? {
        return Err(format!("host_file_rejected: {path}").into());
    }
    let kept = target.try_exists()?;
    vault(true)?;
    if kept {
        let found = fs::symlink_metadata(target)?;
        let copy = stage(
            &previous(path),
            &fs::read(target)?,
            found.permissions().mode() & 0o7777,
            found.gid(),
            false,
        )?;
        // The copy keeps the owner too: an account reads its own `authorized_keys`.
        std::os::unix::fs::fchown(copy.as_file(), Some(found.uid()), None)?;
        persist(copy, &previous(path))?;
        remove(&absent(path))?;
    } else {
        // Restoring then means removing the file, not bringing back an older copy.
        persist(stage(&absent(path), b"", 0o600, 0, false)?, &absent(path))?;
        remove(&previous(path))?;
    }
    stale_unit(path, Some(entry.body)).await?;
    persist(temp, target)?;
    Ok(json!({"path":path,"changed":true,"previousKept":kept}))
}

/// Puts back the content a guarded file had before it was last applied.
pub(super) async fn restore(path: &str) -> Result<Value> {
    let (entry, _) = guarded_entry(path)?;
    let _lock = lock()?;
    rooted(Path::new(entry.path))?;
    vault(false)?;
    if absent(path).try_exists()? {
        let marker = fs::symlink_metadata(absent(path))?;
        if !marker.is_file()
            || marker.uid() != 0
            || marker.len() != 0
            || marker.mode() & 0o077 != 0
            || previous(path).try_exists()?
        {
            return Err("host_file_previous_invalid".into());
        }
        stale_unit(path, None).await?;
        remove(Path::new(entry.path))?;
        remove(&absent(path))?;
        return Ok(json!({"path":path,"restored":true,"removed":true}));
    }
    let kept = previous(path);
    let found = fs::symlink_metadata(&kept)?;
    if !found.is_file() {
        return Err("host_file_previous_invalid".into());
    }
    let body = fs::read(&kept)?;
    let temp = stage(
        Path::new(entry.path),
        &body,
        found.permissions().mode() & 0o7777,
        found.gid(),
        false,
    )?;
    std::os::unix::fs::fchown(temp.as_file(), Some(found.uid()), None)?;
    stale_unit(path, Some(body.as_slice())).await?;
    persist(temp, Path::new(entry.path))?;
    // The copy is used up: a later restore without a new apply has nothing to put back.
    remove(&kept)?;
    Ok(json!({"path":path,"restored":true}))
}
