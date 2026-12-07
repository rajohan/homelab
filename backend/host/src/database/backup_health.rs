//! Read-only checks of the selected database backups, published as fixed numeric textfile
//! metrics.
//!
//! Reads service-manager state and bounded owned manifest and file metadata, never SQL,
//! dump contents, role credentials or subprocess logs. `--stdout` makes no writes.
use super::plan::{full, integer};
use crate::command;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    os::unix::fs::{MetadataExt, PermissionsExt},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const BASE: &str = "/var/lib/homelab-pg-dumps";
const OUTPUT: &str = "/var/lib/node_exporter/textfile_collector/host-health.prom";
const TASK: &str = "db-selected-logical";
const UNIT: &str = "homelab-database-backup";
const OWNER: &str = "homelab-selected-pg-dumps-v1";
const CONFIG: &str = "/etc/homelab-database/backup.json";
// Historical names are accepted only inside owned, validated scheduled backup sets.
const KNOWN_DATABASES: [&str; 12] = [
    "homelab_dashboard",
    "homelab_auth",
    "nextcloud",
    "shlink",
    "aiomanager",
    "aiometadata",
    "aiostreams",
    "pgadmin_config",
    "authelia",
    "crowdsec",
    "prowlarr",
    "prowlarr_log",
];
const SET: &str = r"selected-\d{8}T\d{6}Z-[0-9a-f]{16}";

fn private(path: &Path, directory: bool) -> Option<fs::Metadata> {
    let info = fs::symlink_metadata(path).ok()?;
    let kind = if directory {
        info.is_dir()
    } else {
        info.is_file()
    };
    let mode = if directory { 0o700 } else { 0o600 };
    (kind
        && info.uid() == 0
        && fs::canonicalize(path).ok()? == path
        && info.mode() & 0o7777 == mode)
        .then_some(info)
}
/// A non-empty list of distinct known database names, as a set.
fn selection(value: Option<&Value>) -> Option<BTreeSet<&str>> {
    let list = value?.as_array()?;
    let names: BTreeSet<&str> = list.iter().filter_map(Value::as_str).collect();
    (!names.is_empty()
        && list.iter().all(Value::is_string)
        && names.iter().all(|name| KNOWN_DATABASES.contains(name)))
    .then_some(names)
}
fn names(directory: &Path) -> Option<Vec<String>> {
    fs::read_dir(directory)
        .ok()?
        .map(|entry| entry.ok()?.file_name().into_string().ok())
        .collect()
}
/// Seconds since the epoch of a set's `YYYYMMDDTHHMMSSZ` stamp.
fn created(stamp: &str) -> Option<f64> {
    let part = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<u32>().ok();
    let year = i32::try_from(part(0..4)?).ok().filter(|year| *year >= 1)?;
    let moment = chrono::NaiveDate::from_ymd_opt(year, part(4..6)?, part(6..8)?)?
        .and_hms_opt(part(9..11)?, part(11..13)?, part(13..15)?)?;
    Some(moment.and_utc().timestamp() as f64)
}

/// The creation time of the newest valid set that covers every current database, or zero.
/// `None` when anything about the backup directory is not as this host writes it.
fn manifests(now: f64) -> Option<f64> {
    private(Path::new(CONFIG), false)?;
    let config: Value = serde_json::from_str(&fs::read_to_string(CONFIG).ok()?).ok()?;
    let expected = config.as_object()?.get("databases")?.as_array()?;
    let current = selection(config.get("databases"))?;
    if current.len() != expected.len() {
        return None;
    }
    let base = Path::new(BASE);
    private(base, true)?;
    let owner = base.join(".owner");
    if fs::metadata(&owner).ok()?.len() > 100 {
        return None;
    }
    private(&owner, false)?;
    if fs::read_to_string(&owner).ok()?.trim() != OWNER {
        return None;
    }
    let entries = names(base)?;
    if entries.len() > 64 {
        return None;
    }
    let mut newest = 0.0_f64;
    for name in entries.iter().filter(|name| full(SET, name)) {
        let directory = base.join(name);
        private(&directory, true)?;
        let manifest = directory.join("manifest.json");
        if private(&manifest, false)?.len() > 16384 {
            return None;
        }
        let data: Value =
            serde_json::from_str(&fs::read_to_string(&manifest).ok()?).ok()?;
        let data = data.as_object()?;
        let stamp = name.get(9..25)?;
        let selected = selection(data.get("databases"))?;
        if data.get("owner").and_then(Value::as_str) != Some(OWNER)
            || data.get("set").and_then(Value::as_str) != Some(name)
            || data.get("created_utc").and_then(Value::as_str) != Some(stamp)
        {
            return None;
        }
        let files = data.get("files")?.as_object()?;
        let mut wanted: BTreeSet<String> =
            selected.iter().map(|d| format!("{d}.dump")).collect();
        wanted.insert("globals.sql".to_owned());
        if files.keys().cloned().collect::<BTreeSet<_>>() != wanted {
            return None;
        }
        wanted.insert("manifest.json".to_owned());
        if names(&directory)?.into_iter().collect::<BTreeSet<_>>() != wanted {
            return None;
        }
        for (file, metadata) in files {
            let metadata = metadata.as_object()?;
            let bytes = metadata.get("bytes").and_then(integer).filter(|b| *b > 0)?;
            let sha256 = match metadata.get("sha256") {
                None => "",
                Some(value) => value.as_str()?,
            };
            if !full("[0-9a-f]{64}", sha256)
                || private(&directory.join(file), false)?.len() != bytes as u64
            {
                return None;
            }
        }
        let created = created(stamp)?;
        if created > now + 300.0 {
            return None;
        }
        // A known historical superset still covers every current database.
        // Older sets without Shlink cannot satisfy current coverage.
        if current.is_subset(&selected) {
            newest = newest.max(created);
        }
    }
    Some(newest)
}

async fn show(unit: &str, properties: [&str; 3]) -> Option<BTreeMap<String, String>> {
    let args = [
        "show",
        unit,
        "-p",
        properties[0],
        "-p",
        properties[1],
        "-p",
        properties[2],
    ];
    let (status, text) = command::capture_with_timeout(
        "/usr/bin/systemctl",
        args,
        false,
        Duration::from_secs(6),
    )
    .await
    .ok()?;
    if !status.success() || text.len() > 65536 {
        return None;
    }
    Some(
        text.lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.to_owned(), value.to_owned()))
            .collect(),
    )
}

fn metric(lines: &mut Vec<String>, name: &str, value: f64, label: Option<(&str, &str)>) {
    let labels = label.map_or(String::new(), |(key, value)| {
        format!("{{{key}=\"{value}\"}}")
    });
    lines.push(format!("{name}{labels} {value:?}"));
}
async fn unit_metrics(latest: f64) -> Option<Vec<String>> {
    let service = show(
        &format!("{UNIT}.service"),
        ["LoadState", "Result", "ActiveState"],
    )
    .await?;
    let timer = show(
        &format!("{UNIT}.timer"),
        ["LoadState", "UnitFileState", "ActiveState"],
    )
    .await?;
    let is = |unit: &BTreeMap<String, String>, key: &str, value: &str| {
        unit.get(key).is_some_and(|found| found == value)
    };
    if !is(&service, "LoadState", "loaded") || !is(&timer, "LoadState", "loaded") {
        return None;
    }
    let failed = !is(&service, "Result", "success");
    let flag = |value: bool| f64::from(u8::from(value));
    let mut lines = Vec::new();
    for (name, value) in [
        ("current_failed", flag(failed)),
        (
            "current_running",
            flag(
                is(&service, "ActiveState", "active")
                    || is(&service, "ActiveState", "activating"),
            ),
        ),
        (
            "timer_enabled",
            flag(is(&timer, "UnitFileState", "enabled")),
        ),
        ("timer_active", flag(is(&timer, "ActiveState", "active"))),
        ("last_success_timestamp_seconds", latest),
        ("history_known", flag(latest > 0.0 || failed)),
        ("last_completed_success", flag(latest > 0.0 && !failed)),
        ("max_age_seconds", 32.0 * 3600.0),
    ] {
        metric(
            &mut lines,
            &format!("homelab_backup_{name}"),
            value,
            Some(("task", TASK)),
        );
    }
    Some(lines)
}
async fn collect(now: f64) -> String {
    const SUCCESS: &str = "homelab_host_health_collector_success";
    let mut lines = Vec::new();
    let latest = manifests(now);
    metric(
        &mut lines,
        SUCCESS,
        f64::from(u8::from(latest.is_some())),
        Some(("collector", "backup-manifest")),
    );
    let unit = unit_metrics(latest.unwrap_or(0.0)).await;
    let unit_ok = f64::from(u8::from(unit.is_some()));
    lines.extend(unit.unwrap_or_default());
    metric(
        &mut lines,
        SUCCESS,
        unit_ok,
        Some(("collector", "backup-unit")),
    );
    metric(
        &mut lines,
        "homelab_host_health_last_run_timestamp_seconds",
        now,
        None,
    );
    lines.join("\n") + "\n"
}

fn publish(text: &str) -> crate::Result<()> {
    let output = Path::new(OUTPUT);
    let parent = output.parent().ok_or("Untrusted metric directory")?;
    let info = fs::symlink_metadata(parent)?;
    let target = match fs::symlink_metadata(output) {
        Ok(target) => Some(target),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if !info.is_dir()
        || info.uid() != 0
        || info.mode() & 0o022 != 0
        || fs::canonicalize(parent)? != parent
        || target.as_ref().is_some_and(|t| t.file_type().is_symlink())
    {
        return Err("Untrusted metric directory".into());
    }
    if target.is_some_and(|t| !t.is_file() || t.uid() != 0) {
        return Err("Untrusted metric file".into());
    }
    let mut temporary = tempfile::Builder::new()
        .prefix(".db-backup-health.")
        .tempfile_in(parent)?;
    temporary
        .as_file()
        .set_permissions(fs::Permissions::from_mode(0o644))?;
    temporary.write_all(text.as_bytes())?;
    temporary.as_file().sync_all()?;
    temporary.persist(output)?;
    Ok(())
}

/// `database-backup-health [--stdout]`
pub(crate) async fn run(args: &[String]) -> crate::Result<()> {
    let stdout = match args {
        [] => false,
        [flag] if flag == "--stdout" => true,
        _ => return Err("invalid_database_arguments".into()),
    };
    if !super::root() || super::hostname().ok().as_deref() != Some("db") {
        eprintln!("Run as root on DB only");
        return Err("database_health_refused".into());
    }
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
    let output = collect(now).await;
    if stdout {
        std::io::stdout().lock().write_all(output.as_bytes())?;
        Ok(())
    } else {
        publish(&output)
    }
}
