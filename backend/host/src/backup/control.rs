//! Fixed local operations for the existing pve-backups store. No key, arbitrary
//! command, archive, log, task ID or filesystem path is supplied by the caller.
use super::targets::{Control, Operation};
use crate::{Result, command};
use serde_json::{Value, json};
use std::time::Duration;

const PBS: &str = "/usr/sbin/proxmox-backup-debug";
const PVE: &str = "/usr/bin/pvesh";
const PROTECTION: &str = "/admin/datastore/pve-backups/protected";
const VERIFY: &str = "/admin/datastore/pve-backups/verify";
const DEADLINE: Duration = Duration::from_secs(2 * 60 * 60 + 30);

async fn execute(program: &str, args: &[&str], limit: Duration) -> Result<String> {
    let (status, text) =
        command::capture_with_timeout(program, args, false, limit).await?;
    if !status.success() {
        return Err("backup_command_failed".into());
    }
    Ok(text)
}

async fn api(program: &str, args: &[&str]) -> Result<Value> {
    let mut cmd = args.to_vec();
    cmd.extend(["--output-format", "json"]);
    let output = execute(program, &cmd, Duration::from_secs(30)).await?;
    Ok(serde_json::from_str(&output)?)
}

fn is_guest(v: &Value, kind: &str, id: &str) -> bool {
    let expected = if kind == "vm" { "qemu" } else { "lxc" };
    v["type"] == expected
        && v["node"] == "pve"
        && v["vmid"].as_u64().is_some_and(|n| n.to_string() == id)
        && matches!(v["status"].as_str(), Some("running" | "stopped"))
        && (v["template"].is_null() || v["template"] == false || v["template"] == 0)
}

fn storage_matches(storage: &Value) -> bool {
    storage["type"] == "pbs"
        && storage["server"] == "pbs.home.rajohan.no"
        && storage["datastore"] == "pve-backups"
        && (storage["namespace"].is_null() || storage["namespace"] == "")
        && (storage["port"].is_null() || storage["port"] == 8007)
        && (storage["disable"].is_null()
            || storage["disable"] == 0
            || storage["disable"] == false)
}

async fn guest(kind: &str, id: &str, protected: bool) -> Result<()> {
    let storage = api(PVE, &["get", "/storage/pbs-pve"]).await?;
    let guests = api(PVE, &["get", "/cluster/resources", "--type", "vm"]).await?;
    if !storage_matches(&storage)
        || !guests
            .as_array()
            .is_some_and(|items| items.iter().any(|g| is_guest(g, kind, id)))
    {
        return Err("backup_target_changed".into());
    }
    let active = api(
        PVE,
        &[
            "get",
            "/nodes/pve/tasks",
            "--source",
            "active",
            "--typefilter",
            "vzdump",
            "--limit",
            "1",
        ],
    )
    .await?;
    if !active.as_array().is_some_and(Vec::is_empty) {
        return Err("backup_busy".into());
    }
    // The transient unit owns vzdump and its Nextcloud resume hook. Losing
    // the SSH client or timing out the wait must not kill the guest backup.
    // Wait for the unit's exit status. Retention belongs to PBS.
    execute(
        "/usr/bin/systemd-run",
        &[
            "--unit=homelab-vzdump",
            "--service-type=exec",
            "--collect",
            "--wait",
            "--quiet",
            "/usr/bin/vzdump",
            id,
            "--storage",
            "pbs-pve",
            "--mode",
            "snapshot",
            "--remove",
            "0",
            "--protected",
            if protected { "1" } else { "0" },
            "--lockwait",
            "0",
            "--quiet",
            "1",
            "--script",
            "/usr/local/libexec/homelab-vzdump-hook",
        ],
        DEADLINE,
    )
    .await?;
    Ok(())
}

async fn service(unit: &str) -> Result<()> {
    let state = execute(
        "/usr/bin/systemctl",
        &["show", unit, "--property=ActiveState", "--value"],
        Duration::from_secs(10),
    )
    .await?;
    if !matches!(state.trim(), "inactive" | "failed") {
        return Err("backup_busy".into());
    }
    execute("/usr/bin/systemctl", &["start", unit], DEADLINE).await?;
    Ok(())
}

async fn verify(args: &[&str]) -> Result<()> {
    let mut request = vec!["api", "create", VERIFY, "--ignore-verified", "false"];
    request.extend_from_slice(args);
    let task = api(PBS, &request).await?;
    // The JSON form returns a UPID immediately. Only the server's reply may select a task.
    let upid = task
        .as_str()
        .filter(|s| {
            s.starts_with("UPID:")
                && s.len() <= 512
                && s.contains(":verify_snapshot:")
                && !s.contains(['/', '?', '#'])
                && !s.chars().any(char::is_control)
        })
        .ok_or("invalid_backup_task")?;
    let path = format!("/nodes/localhost/tasks/{upid}/status");
    tokio::time::timeout(DEADLINE, async {
        loop {
            let state = api(PBS, &["api", "get", &path]).await?;
            if state["upid"] != upid || state["type"] != "verify_snapshot" {
                return Err("unexpected_backup_task".into());
            }
            match state["status"].as_str() {
                Some("stopped") if state["exitstatus"] == "OK" => return Ok(()),
                Some("stopped") => return Err("verification_failed".into()),
                Some("running") => tokio::time::sleep(Duration::from_secs(8)).await,
                _ => return Err("unexpected_backup_result".into()),
            }
        }
    })
    .await?
}

async fn set_protection(args: &[&str], desired: bool) -> Result<()> {
    let mut read = vec!["api", "get", PROTECTION];
    read.extend_from_slice(args);
    if api(PBS, &read).await?.as_bool() != Some(!desired) {
        return Err("backup_target_changed".into());
    }
    let mut change = vec![
        "api",
        "set",
        PROTECTION,
        "--protected",
        if desired { "true" } else { "false" },
    ];
    change.extend_from_slice(args);
    execute(PBS, &change, Duration::from_secs(30)).await?;
    if api(PBS, &read).await?.as_bool() != Some(desired) {
        return Err("backup_protection_unconfirmed".into());
    }
    Ok(())
}

async fn snapshot(operation: Operation, kind: &str, id: &str, time: i64) -> Result<()> {
    let active = api(
        PBS,
        &[
            "api",
            "get",
            "/nodes/localhost/tasks",
            "--running",
            "true",
            "--store",
            "pve-backups",
        ],
    )
    .await?;
    if !active.as_array().is_some_and(Vec::is_empty) {
        return Err("backup_busy".into());
    }
    let at = time.to_string();
    let args = [
        "--backup-type",
        kind,
        "--backup-id",
        id,
        "--backup-time",
        &at,
    ];
    match operation {
        Operation::Verify => verify(&args).await,
        Operation::Protect | Operation::Unprotect => {
            set_protection(&args, operation == Operation::Protect).await
        }
        _ => Err("invalid_snapshot_operation".into()),
    }
}

async fn perform(control: &Control) -> Result<()> {
    #[cfg(unix)]
    let _lock =
        super::tools::lock(std::path::Path::new("/run/homelab-backup-control.lock"))?
            .ok_or("backup_busy")?;
    let (kind, id) = control
        .group
        .split_once('/')
        .ok_or("invalid_backup_group")?;
    if !control.operation.creates() {
        return snapshot(control.operation, kind, id, control.time).await;
    }
    match control.group.as_str() {
        "host/sentinel" => service("sentinel-backup.service").await,
        "host/pve" => service("pve-backup.service").await,
        _ => guest(kind, id, control.operation == Operation::BackupProtected).await,
    }
}

pub(crate) async fn run(control: Control) -> Result<Value> {
    #[cfg(unix)]
    let root = crate::local::root();
    #[cfg(not(unix))]
    let root = false;
    if !root
        || !(1..=8_000_000_000).contains(&control.time)
        || control.operation.host(&control.group)
            != Some(crate::short_hostname()?.as_str())
    {
        return Err("invalid_backup_request".into());
    }
    // Only return a small, closed set of outcomes. Do not forward tool output.
    Ok(match perform(&control).await {
        Ok(()) => json!({"result":"completed"}),
        Err(e) => {
            let reason = match e.to_string().as_str() {
                "backup_busy" => "busy",
                "backup_target_changed" => "changed",
                "verification_failed" => "verificationFailed",
                _ => "unconfirmed",
            };
            json!({"result":reason})
        }
    })
}
