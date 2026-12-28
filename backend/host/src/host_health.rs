//! Read-only backup, ZFS, UPS and Proxmox sign-in checks on PVE, PBS, DB and Sentinel.
//!
//! The numeric state file and the text file for the Node Exporter are the only writes.
//! No task is started, nothing is repaired or restarted, and no UPS command is sent.

use crate::{
    Result,
    monitoring::{self, Output},
};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::Path,
    time::{Duration, Instant},
};

const SUCCESS_ID: &str = "39f53479d3a045ac8e11786248231fbf";
const FAILURE_ID: &str = "be02cf6855d2428ba40df7e9d022f03d";
const BACKUP_MAX_AGE_SECONDS: f64 = 32.0 * 3600.0;
const HOST_UNITS: [(&str, &str, &str); 3] = [
    ("pve", "pve-backup", "pve-host"),
    ("sentinel", "sentinel-backup", "sentinel-host"),
    ("pbs", "pbs-recovery", "pbs-config"),
];
use crate::backup::targets::PBS_BACKUPS;

const STATE: &str = "/var/lib/homelab-monitoring/host-health-state.json";
const TEXTFILE: &str = "/var/lib/node_exporter/textfile_collector/host-health.prom";
const AUTH: &str = "https://auth.rajohan.no";

/// Newest success and failure per task, in Unix seconds. Zero means never seen.
#[derive(Clone, Copy, Default, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    success: f64,
    failure: f64,
}
type State = BTreeMap<String, Record>;

fn allowed(task: &str) -> bool {
    matches!(task, "pve-guest-job" | "pbs-verification")
        || HOST_UNITS.iter().any(|unit| unit.2 == task)
        || PBS_BACKUPS.iter().any(|backup| backup.1 == task)
}

fn checked(value: f64, maximum: f64) -> Result<f64> {
    if !value.is_finite() || value < 0.0 || value > maximum {
        return Err("invalid_numeric_result".into());
    }
    Ok(value)
}

fn number(value: &Value) -> Result<f64> {
    match value {
        Value::Number(n) => n.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
    .ok_or_else(|| "invalid_numeric_result".into())
}

fn completed(end: Option<&Value>) -> bool {
    !matches!(end, None | Some(Value::Null))
}

async fn run(args: &[&str], deadline: Instant, seconds: u64) -> Result<String> {
    let remaining = deadline
        .checked_duration_since(Instant::now())
        .filter(|left| !left.is_zero())
        .ok_or("collector_deadline")?
        .min(Duration::from_secs(seconds));
    let (status, text) = monitoring::read_only(args, remaining).await?;
    if !status.success() {
        return Err("read_only_command_failed".into());
    }
    Ok(text)
}

fn key_values(text: &str, separator: char) -> BTreeMap<&str, &str> {
    text.lines()
        .filter_map(|line| line.split_once(separator))
        .map(|(key, value)| (key, value.trim()))
        .collect()
}

fn sample(name: &str, value: f64, labels: &[(&str, &str)]) -> String {
    let mut labels = labels.to_vec();
    labels.sort_unstable();
    let mut line = name.to_owned();
    for (index, (key, text)) in labels.iter().enumerate() {
        let quoted = Value::from(*text);
        let _ = write!(line, "{}{key}={quoted}", if index == 0 { '{' } else { ',' });
    }
    if !labels.is_empty() {
        line.push('}');
    }
    let _ = write!(line, " {value:.6}");
    line
}

fn flag(value: bool) -> f64 {
    f64::from(u8::from(value))
}

fn update_event(
    state: &mut State,
    task: &str,
    timestamp: f64,
    success: bool,
    now: f64,
) -> Result<()> {
    if !allowed(task) {
        return Err("unexpected_task_label".into());
    }
    let timestamp = checked(timestamp, now + 300.0)?;
    if timestamp <= 0.0 {
        return Ok(());
    }
    let record = state.entry(task.to_owned()).or_default();
    let slot = if success {
        &mut record.success
    } else {
        &mut record.failure
    };
    *slot = slot.max(timestamp);
    Ok(())
}

fn journal_events(
    text: &str,
    unit: &str,
    state: &mut State,
    task: &str,
    now: f64,
) -> Result<()> {
    for line in text.lines() {
        let row: Value = serde_json::from_str(line)?;
        let field = |key: &str| row.get(key).and_then(Value::as_str);
        // Match events from the service manager, not text printed by the backup process.
        if !row.is_object() || field("_PID") != Some("1") || field("UNIT") != Some(unit) {
            continue;
        }
        let success = match field("MESSAGE_ID") {
            Some(SUCCESS_ID) if field("JOB_RESULT") == Some("done") => true,
            Some(FAILURE_ID) => false,
            _ => continue,
        };
        let micros = match row.get("__REALTIME_TIMESTAMP") {
            Some(Value::String(text)) => text.trim().parse::<i64>().ok(),
            Some(Value::Number(n)) => n.as_i64(),
            _ => None,
        }
        .ok_or("invalid_journal_timestamp")?;
        update_event(state, task, micros as f64 / 1e6, success, now)?;
    }
    Ok(())
}

fn rows(text: &str) -> Result<Vec<serde_json::Map<String, Value>>> {
    Ok(serde_json::from_str(text)?)
}

fn pbs_events(text: &str, state: &mut State, now: f64) -> Result<()> {
    for row in rows(text)? {
        let field = |key: &str| row.get(key).and_then(Value::as_str);
        // A running task is neither a success nor a failure.
        let (Some(status), true) = (field("status"), completed(row.get("endtime")))
        else {
            continue;
        };
        let task = match (field("worker_type"), field("worker_id")) {
            (Some("backup"), Some(id)) => PBS_BACKUPS
                .iter()
                .find(|backup| backup.0 == id)
                .map(|backup| backup.1),
            // The daily job retains its original PBS ID and task history.
            (Some("verificationjob"), Some("pve-backups:pve-weekly-verify")) => {
                Some("pbs-verification")
            }
            _ => None,
        };
        if let Some(task) = task {
            update_event(state, task, number(&row["endtime"])?, status == "OK", now)?;
        }
    }
    Ok(())
}

fn pve_events(text: &str, state: &mut State, now: f64) -> Result<()> {
    for row in rows(text)? {
        let field = |key: &str| row.get(key).and_then(Value::as_str);
        // An empty ID is the scheduled job for all guests. A later success of one guest
        // must not hide a failure of the complete scheduled job.
        if let (Some("vzdump"), Some(""), Some("pve"), Some(status), true) = (
            field("type"),
            field("id"),
            field("node"),
            field("status"),
            completed(row.get("endtime")),
        ) {
            let ended = number(&row["endtime"])?;
            update_event(state, "pve-guest-job", ended, status == "OK", now)?;
        }
    }
    Ok(())
}

fn task_metrics(state: &State, expected: &[&str]) -> Vec<String> {
    let mut lines = Vec::new();
    for task in expected {
        let record = state.get(*task).copied().unwrap_or_default();
        let (successful, failed) = (record.success, record.failure);
        let labels = [("task", *task)];
        lines.extend([
            sample(
                "homelab_backup_last_success_timestamp_seconds",
                successful,
                &labels,
            ),
            sample(
                "homelab_backup_last_failure_timestamp_seconds",
                failed,
                &labels,
            ),
            sample(
                "homelab_backup_history_known",
                flag(successful.max(failed) > 0.0),
                &labels,
            ),
            sample(
                "homelab_backup_last_completed_success",
                flag(successful > 0.0 && successful >= failed),
                &labels,
            ),
            sample(
                "homelab_backup_max_age_seconds",
                BACKUP_MAX_AGE_SECONDS,
                &labels,
            ),
        ]);
    }
    lines
}

fn ups_metrics(text: &str, lines: &mut Vec<String>) -> Result<()> {
    let values = key_values(text, ':');
    let tokens = values
        .get("ups.status")
        .map(|status| status.split_whitespace().collect::<Vec<_>>())
        .unwrap_or_default();
    let has = |token: &str| tokens.contains(&token);
    // Critical flags still reach the alert rules when the line state or a sensor is bad.
    if !tokens.is_empty() {
        lines.push(sample("homelab_ups_low_battery", flag(has("LB")), &[]));
        lines.push(sample("homelab_ups_forced_shutdown", flag(has("FSD")), &[]));
    }
    if has("OL") == has("OB") {
        return Err("ups_line_state_unclear".into());
    }
    lines.push(sample("homelab_ups_online", flag(has("OL")), &[]));
    lines.push(sample("homelab_ups_on_battery", flag(has("OB")), &[]));
    let reading = |field: &str, maximum: f64| {
        values.get(field).map(|text| {
            checked(
                text.parse::<f64>().map_err(|_| "invalid_numeric_result")?,
                maximum,
            )
        })
    };
    for (field, metric, maximum) in [
        (
            "battery.charge",
            "homelab_ups_battery_charge_percent",
            100.0,
        ),
        (
            "battery.runtime",
            "homelab_ups_battery_runtime_seconds",
            10.0 * 86400.0,
        ),
    ] {
        if let Some(value) = reading(field, maximum) {
            lines.push(sample(metric, value?, &[]));
        }
    }
    // Optional sensors must not suppress line state or low battery monitoring. A missing
    // or invalid reading stays absent and never becomes a measured zero. Load may exceed
    // 100% during overload, so it is not clamped to 100%.
    for (field, metric, maximum) in [
        ("ups.load", "homelab_ups_load_percent", 1000.0),
        ("input.voltage", "homelab_ups_input_voltage_volts", 1000.0),
        (
            "battery.voltage",
            "homelab_ups_battery_voltage_volts",
            1000.0,
        ),
        (
            "ups.realpower.nominal",
            "homelab_ups_nominal_power_watts",
            1_000_000.0,
        ),
        (
            "battery.charge.low",
            "homelab_ups_battery_charge_low_percent",
            100.0,
        ),
        (
            "battery.runtime.low",
            "homelab_ups_battery_runtime_low_seconds",
            10.0 * 86400.0,
        ),
        (
            "input.transfer.low",
            "homelab_ups_input_transfer_low_volts",
            1000.0,
        ),
        (
            "input.transfer.high",
            "homelab_ups_input_transfer_high_volts",
            1000.0,
        ),
    ] {
        if let Some(Ok(value)) = reading(field, maximum) {
            lines.push(sample(metric, value, &[]));
        }
    }
    Ok(())
}

fn zfs_metrics(text: &str) -> Result<Vec<String>> {
    let mut found = BTreeMap::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let columns = line.split_whitespace().collect::<Vec<_>>();
        let [pool, health] = columns.as_slice() else {
            return Err("unexpected_zpool_format".into());
        };
        found.insert(*pool, *health);
    }
    // The expected pools are fixed, so an absent pool cannot silently disappear.
    Ok(["rpool", "vault"]
        .into_iter()
        .flat_map(|pool| {
            let labels = [("pool", pool)];
            [
                sample(
                    "homelab_zfs_pool_present",
                    flag(found.contains_key(pool)),
                    &labels,
                ),
                sample(
                    "homelab_zfs_pool_healthy",
                    flag(found.get(pool) == Some(&"ONLINE")),
                    &labels,
                ),
            ]
        })
        .collect())
}

fn load_state(now: f64) -> Result<State> {
    use std::os::unix::fs::MetadataExt;
    let path = Path::new(STATE);
    let info = match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(State::new()),
        other => other?,
    };
    if !info.is_file()
        || info.len() > 16384
        || info.uid() != 0
        || info.mode() & 0o7777 != 0o600
    {
        return Err("invalid_state_file".into());
    }
    let text = std::fs::read_to_string(path)?;
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Cache {
        version: u8,
        tasks: State,
    }
    let cache: Cache = serde_json::from_str(&text)?;
    if !text.is_ascii() || cache.version != 1 {
        return Err("unexpected_state_schema".into());
    }
    for (task, record) in &cache.tasks {
        if !allowed(task) {
            return Err("unexpected_state_fields".into());
        }
        checked(record.success, now + 300.0)?;
        checked(record.failure, now + 300.0)?;
    }
    Ok(cache.tasks)
}

/// Read the OIDC discovery document from this host over one IP family. No credentials,
/// cookies, source address binding or TLS bypass are used, so IPv6 observes the same
/// default source address selection as a Proxmox sign-in.
async fn auth_ready(host: &str, family: &str, deadline: Instant) -> Result<bool> {
    let family_flag = if family == "ipv6" { "-6" } else { "-4" };
    let address = format!("{AUTH}/.well-known/openid-configuration");
    let discovery: serde_json::Map<String, Value> = serde_json::from_str(
        &run(
            &[
                "curl",
                family_flag,
                "--fail",
                "--silent",
                "--show-error",
                "--connect-timeout",
                "2",
                "--max-time",
                "4",
                "--proto",
                "=https",
                &address,
            ],
            deadline,
            5,
        )
        .await?,
    )?;
    let mut ready = [
        ("issuer", ""),
        ("authorization_endpoint", "/authorize"),
        ("token_endpoint", "/token"),
        ("jwks_uri", "/jwks"),
    ]
    .iter()
    .all(|(key, path)| {
        discovery.get(*key).and_then(Value::as_str) == Some(&format!("{AUTH}{path}"))
    });
    if family == "ipv6" {
        let text = run(
            &["ip", "-j", "-6", "route", "get", "fde7:3c56:e387:50::2"],
            deadline,
            5,
        )
        .await?;
        let routes: Vec<Value> = serde_json::from_str(&text)?;
        let expected = if host == "pve" {
            "fde7:3c56:e387:10::10"
        } else {
            "fde7:3c56:e387:10::11"
        };
        ready = ready
            && routes.len() == 1
            && routes[0].get("prefsrc").and_then(Value::as_str) == Some(expected);
    }
    Ok(ready)
}

async fn unit_checks(
    name: &str,
    task: &str,
    state: &mut State,
    now: f64,
    deadline: Instant,
) -> Result<Vec<String>> {
    let unit = format!("{name}.service");
    let journal = run(
        &[
            "journalctl",
            "-u",
            &unit,
            "--since",
            "2 days ago",
            "-n",
            "800",
            "-o",
            "json",
            "--output-fields=__REALTIME_TIMESTAMP,_PID,MESSAGE_ID,UNIT,JOB_RESULT",
            "--no-pager",
        ],
        deadline,
        5,
    )
    .await?;
    journal_events(&journal, &unit, state, task, now)?;
    Ok(unit_status(name, task, deadline).await?.0)
}

async fn unit_status(
    name: &str,
    task: &str,
    deadline: Instant,
) -> Result<(Vec<String>, bool)> {
    let unit = format!("{name}.service");
    let timer = format!("{name}.timer");
    let result = run(
        &[
            "systemctl",
            "show",
            &unit,
            "-p",
            "LoadState",
            "-p",
            "Result",
            "-p",
            "ActiveState",
        ],
        deadline,
        5,
    )
    .await?;
    if result.len() > 65536 {
        return Err("unit_output_too_large".into());
    }
    let result = key_values(&result, '=');
    let timer = run(
        &[
            "systemctl",
            "show",
            &timer,
            "-p",
            "LoadState",
            "-p",
            "UnitFileState",
            "-p",
            "ActiveState",
        ],
        deadline,
        5,
    )
    .await?;
    if timer.len() > 65536 {
        return Err("unit_output_too_large".into());
    }
    let timer = key_values(&timer, '=');
    if result.get("LoadState") != Some(&"loaded")
        || timer.get("LoadState") != Some(&"loaded")
    {
        return Err("backup_unit_missing".into());
    }
    let labels = [("task", task)];
    let active = result.get("ActiveState").copied();
    let failed = result.get("Result") != Some(&"success");
    Ok((
        vec![
            sample("homelab_backup_current_failed", flag(failed), &labels),
            sample(
                "homelab_backup_current_running",
                flag(matches!(active, Some("active" | "activating"))),
                &labels,
            ),
            sample(
                "homelab_backup_timer_enabled",
                flag(timer.get("UnitFileState") == Some(&"enabled")),
                &labels,
            ),
            sample(
                "homelab_backup_timer_active",
                flag(timer.get("ActiveState") == Some(&"active")),
                &labels,
            ),
        ],
        failed,
    ))
}

fn section(lines: &mut Vec<String>, name: &str, result: Result<Vec<String>>) {
    let success = result.is_ok();
    lines.extend(result.unwrap_or_default());
    collector_status(lines, name, success);
}
fn collector_status(lines: &mut Vec<String>, name: &str, success: bool) {
    lines.push(sample(
        "homelab_host_health_collector_success",
        flag(success),
        &[("collector", name)],
    ));
}

async fn collect(host: &str, state: &mut State, now: f64) -> Result<String> {
    let deadline = Instant::now() + Duration::from_secs(25);
    let (_, unit, task) = HOST_UNITS
        .into_iter()
        .find(|unit| unit.0 == host)
        .ok_or("unexpected_host")?;
    let mut lines = Vec::new();
    let mut expected = vec![task];
    let checks = unit_checks(unit, task, state, now, deadline).await;
    section(&mut lines, "backup-unit", checks);
    match host {
        "pve" => {
            expected.push("pve-guest-job");
            let tasks = async {
                let text = run(
                    &[
                        "pvesh",
                        "get",
                        "/nodes/pve/tasks",
                        "--source",
                        "all",
                        "--typefilter",
                        "vzdump",
                        "--limit",
                        "100",
                        "--output-format",
                        "json",
                    ],
                    deadline,
                    5,
                )
                .await?;
                pve_events(&text, state, now).map(|()| Vec::new())
            }
            .await;
            section(&mut lines, "pve-tasks", tasks);
            let pools = run(&["zpool", "list", "-H", "-o", "name,health"], deadline, 5)
                .await
                .and_then(|text| zfs_metrics(&text));
            section(&mut lines, "zfs", pools);
        }
        "pbs" => {
            expected.extend(PBS_BACKUPS.iter().map(|backup| backup.1));
            expected.push("pbs-verification");
            let tasks = async {
                let text = run(
                    &[
                        "proxmox-backup-manager",
                        "task",
                        "list",
                        "--all",
                        "true",
                        "--limit",
                        "1000",
                        "--output-format",
                        "json",
                    ],
                    deadline,
                    5,
                )
                .await?;
                pbs_events(&text, state, now).map(|()| Vec::new())
            }
            .await;
            section(&mut lines, "pbs-tasks", tasks);
        }
        _ => {
            let ups = run(&["upsc", "apc@127.0.0.1"], deadline, 5)
                .await
                .and_then(|text| ups_metrics(&text, &mut lines));
            collector_status(&mut lines, "ups", ups.is_ok());
        }
    }
    if host != "sentinel" {
        for family in ["ipv4", "ipv6"] {
            let ready = auth_ready(host, family, deadline).await.unwrap_or(false);
            lines.push(sample(
                "homelab_proxmox_auth_ready",
                flag(ready),
                &[("family", family), ("service", "proxmox-auth")],
            ));
        }
    }
    lines.extend(task_metrics(state, &expected));
    lines.push(sample(
        "homelab_host_health_last_run_timestamp_seconds",
        now,
        &[],
    ));
    Ok(lines.join("\n") + "\n")
}

pub(super) async fn run_verb(options: &[String]) -> Result<()> {
    let stdout = stdout_only(options)?;
    let host = crate::short_hostname()?;
    if !HOST_UNITS.iter().any(|unit| unit.0 == host) || !crate::local::root() {
        return Err("host_health_requires_root_on_pve_pbs_or_sentinel".into());
    }
    let now = monitoring::unix_time()?;
    let loaded = load_state(now);
    let cache_valid = loaded.is_ok();
    let mut state = loaded.unwrap_or_default();
    let previous = state.clone();
    let mut output = collect(&host, &mut state, now).await?;
    output.push_str(&sample(
        "homelab_host_health_collector_success",
        flag(cache_valid),
        &[("collector", "state-cache")],
    ));
    output.push('\n');
    // The state is not rewritten every minute when no task completed, which spares the
    // SD card on Sentinel. A corrupt or untrusted state file is never overwritten: its
    // failure is published while the checks of this run stay available.
    if !stdout && cache_valid && (!Path::new(STATE).exists() || state != previous) {
        monitoring::publish(
            Path::new(STATE),
            &serde_json::to_vec(&serde_json::json!({"tasks":state,"version":1}))?,
            &output_policy(0o600),
        )?;
    }
    emit(&output, stdout)
}

/// A single read-only snapshot, shared by the collector and the direct diagnostic.
async fn catalog_sizes(deadline: Instant) -> Result<BTreeMap<String, u64>> {
    let data = run(
        &[
            "runuser",
            "-u",
            "postgres",
            "--",
            "/usr/bin/psql",
            "-XqAtw",
            "-h",
            "/var/run/postgresql",
            "-p",
            "5432",
            "-d",
            "postgres",
            "-c",
            "BEGIN READ ONLY; SET LOCAL statement_timeout='2s'; \
         SELECT json_object_agg(datname, pg_database_size(oid)) \
         FROM pg_database WHERE NOT datistemplate; COMMIT;",
        ],
        deadline,
        4,
    )
    .await?;
    Ok(serde_json::from_str(&data)?)
}

/// Include maintenance databases in the total without disclosing arbitrary catalog names.
pub(super) async fn database_summary() -> Result<()> {
    if crate::short_hostname()? != "db" || !crate::local::root() {
        return Err("database_summary_refused".into());
    }
    let sizes = catalog_sizes(Instant::now() + Duration::from_secs(5)).await?;
    let total = sizes
        .values()
        .try_fold(0_u64, |sum, &n| sum.checked_add(n))
        .ok_or("invalid_database_sizes")?;
    println!(
        "{}",
        serde_json::json!({
            "nonTemplateDatabases": sizes.len(),
            "totalBytes": total,
        })
    );
    Ok(())
}

/// Only known application names become labels.
async fn database_sizes(deadline: Instant) -> Result<Vec<String>> {
    let sizes = catalog_sizes(deadline).await?;
    let mut lines = Vec::new();
    for (name, bytes) in sizes {
        if crate::database::APPS.contains(&name.as_str()) {
            lines.push(sample(
                "homelab_database_size_bytes",
                bytes as f64,
                &[("database", &name)],
            ));
        }
    }
    if lines.is_empty() {
        return Err("no_application_databases".into());
    }
    Ok(lines)
}

/// DB has no journal cache. Its latest successful run is established by the
/// newest complete set covering the configured databases.
pub(super) async fn run_database(options: &[String]) -> Result<()> {
    let stdout = stdout_only(options)?;
    if crate::short_hostname()? != "db" || !crate::local::root() {
        return Err("database_health_refused".into());
    }
    const TASK: &str = "db-selected-logical";
    let now = monitoring::unix_time()?;
    let deadline = Instant::now() + Duration::from_secs(12);
    let latest = crate::database::backup::latest(now);
    let mut lines = Vec::new();
    collector_status(&mut lines, "backup-manifest", latest.is_ok());
    let latest = latest.ok().flatten();
    let success = latest.as_ref().map_or(0.0, |set| set.created);
    if let Some(set) = latest {
        for (item, (bytes, limit)) in set.sizes {
            let labels = [("item", item.as_str())];
            lines.push(sample(
                "homelab_database_backup_bytes",
                bytes as f64,
                &labels,
            ));
            lines.push(sample(
                "homelab_database_backup_limit_bytes",
                limit as f64,
                &labels,
            ));
        }
    }
    let (unit, sizes) = tokio::join!(
        unit_status("homelab-database-backup", TASK, deadline),
        database_sizes(deadline)
    );
    section(&mut lines, "database-sizes", sizes);
    collector_status(&mut lines, "backup-unit", unit.is_ok());
    if let Ok((checks, failed)) = unit {
        lines.extend(checks);
        let labels = [("task", TASK)];
        for (metric, value) in [
            ("last_success_timestamp_seconds", success),
            ("history_known", flag(success > 0.0 || failed)),
            ("last_completed_success", flag(success > 0.0 && !failed)),
            ("max_age_seconds", BACKUP_MAX_AGE_SECONDS),
        ] {
            lines.push(sample(&format!("homelab_backup_{metric}"), value, &labels));
        }
    }
    lines.push(sample(
        "homelab_host_health_last_run_timestamp_seconds",
        now,
        &[],
    ));
    emit(&(lines.join("\n") + "\n"), stdout)
}

fn stdout_only(options: &[String]) -> Result<bool> {
    match options {
        [] => Ok(false),
        [flag] if flag == "--stdout" => Ok(true),
        _ => Err("invalid_host_health_option".into()),
    }
}

fn output_policy(mode: u32) -> Output<'static> {
    Output {
        prefix: ".host-health.",
        mode,
        root_directory: true,
        forbidden: 0o022,
    }
}

fn emit(text: &str, stdout: bool) -> Result<()> {
    if stdout {
        use std::io::Write;
        std::io::stdout().lock().write_all(text.as_bytes())?;
        Ok(())
    } else {
        monitoring::publish(Path::new(TEXTFILE), text.as_bytes(), &output_policy(0o644))
    }
}
