//! The hook vzdump calls for every guest. It acts for the Nextcloud virtual machine
//! only, which is prepared before its backup and resumed after it.
use super::tools::{Step, Stop};
use serde_json::Value;
use std::time::Duration;
use tokio::process::Command;

const FAILED: &str = "Nextcloud PBS preparation/resume failed; inspect VM109. Backup must not be accepted without preparation.";

/// `rest` is the backup mode and the guest, which vzdump adds for the phases of a guest.
pub(super) async fn run(phase: &str, rest: &[String]) -> Step<()> {
    let phases = ["backup-start", "backup-end", "backup-abort"];
    if rest.get(1).map(String::as_str) != Some("109") || !phases.contains(&phase) {
        return Ok(());
    }
    let action = if phase == "backup-start" {
        "prepare"
    } else {
        "resume"
    };
    let mut command = Command::new("/usr/sbin/qm");
    command
        .args(["guest", "exec", "109", "--timeout", "240", "--"])
        .args([
            "/usr/local/libexec/homelab-host",
            "nextcloud-backup",
            action,
        ])
        .kill_on_drop(true);
    // Nothing the guest printed is shown.
    let output = tokio::time::timeout(Duration::from_secs(260), command.output()).await;
    let Ok(Ok(output)) = output else {
        return Err(Stop::new(FAILED));
    };
    if !output.status.success() {
        return Err(Stop::new(FAILED));
    }
    let response = serde_json::from_slice::<Value>(&output.stdout).ok();
    if response.and_then(|value| value.get("exitcode")?.as_i64()) != Some(0) {
        return Err(Stop::new(
            "Nextcloud backup helper rejected the operation. No private output displayed.",
        ));
    }
    println!("Nextcloud PBS hook: {action} successful.");
    Ok(())
}
