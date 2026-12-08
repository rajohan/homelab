//! What Sentinel does when a upssched timer fires. upssched starts this as the `nut`
//! user with the timer name as the only argument.
use crate::{Result, command};
use std::{process::Stdio, time::Duration};

async fn run(path: &str, args: &[&str]) -> Result<bool> {
    let mut tool = command::prepared(path, args, false, None)?;
    // What the tool prints goes where upssched's own messages go.
    tool.stdout(Stdio::inherit()).stderr(Stdio::inherit());
    let status = tokio::time::timeout(Duration::from_secs(15), tool.status())
        .await
        .map_err(|_| "nut_command_timed_out")??;
    Ok(status.success())
}

async fn log(message: &str) -> Result<bool> {
    run("/usr/bin/logger", &["-t", "nut-upssched", message]).await
}

pub(crate) async fn timer(name: &str) -> Result<()> {
    if name == "shutdown-timer" {
        // The shutdown is requested whether or not the line reaches the log.
        let _ =
            log("UPS on battery for 30 seconds. Initiating coordinated shutdown").await;
        if !run("/usr/sbin/upsmon", &["-c", "fsd"]).await? {
            return Err("nut_shutdown_request_failed".into());
        }
    } else if !log(&format!("Unhandled event: {name}")).await? {
        return Err("nut_log_failed".into());
    }
    Ok(())
}
