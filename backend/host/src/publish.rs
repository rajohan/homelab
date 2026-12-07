use crate::Result;
use homelab_mcp_client::Dashboard;
use serde_json::Value;
use std::env;

/// Only a measured report is sent with the credential of this host's registered publisher.
pub async fn send(report: Value) -> Result<()> {
    if serde_json::to_vec(&report)?.len() > 950_000 {
        return Err("Inventory exceeds the request budget".into());
    }
    let client = Dashboard::new(
        &env::var("HOMELAB_DASHBOARD_ORIGIN")?,
        env::var("HOMELAB_DASHBOARD_UPDATE_TOKEN")?,
    )?;
    if client.call("ops_updates_publish", report).await?["accepted"] != true {
        return Err("Inventory publication was not accepted".into());
    }
    Ok(())
}

/// The Doppler configuration that holds a source's publisher credential.
fn config(source: &str) -> String {
    match source {
        "nas" | "nextcloud" => format!("apps_updates_{source}"),
        _ => format!("updates_core_{source}"),
    }
}

/// Where the token for that configuration is kept on the source's host.
pub(crate) fn token(source: &str) -> String {
    format!("/etc/doppler/rajohan-{}.token", config(source))
}

/// Runs `publish` for one registered source under that source's Doppler configuration,
/// which holds the dashboard origin and the publisher credential. Doppler keeps an
/// encrypted copy in the state directory for a start without network.
pub(crate) fn under_doppler(source: &str) -> Result<()> {
    const SOURCES: [&str; 11] = [
        "adguard",
        "db",
        "edge",
        "main",
        "mesh",
        "monitor",
        "nas",
        "nextcloud",
        "pbs",
        "pve",
        "sentinel",
    ];
    if !SOURCES.contains(&source) {
        return Err("invalid_update_source".into());
    }
    let config = config(source);
    let token = crate::files::read(std::path::Path::new(&token(source)), 4096)?;
    let token = String::from_utf8(token)?;
    let mut doppler = std::process::Command::new("/usr/bin/doppler");
    doppler
        .args(["run", "--project", "rajohan", "--config", &config])
        .args(["--config-dir", &format!("/run/homelab-updates-{source}")])
        .arg("--fallback")
        .arg(format!(
            "/var/lib/homelab-updates-{source}/doppler.encrypted.json"
        ))
        .args(["--no-check-version", "--no-liveness-ping"])
        .args(["--attempts", "2", "--timeout", "10s", "--"])
        .args(["/usr/local/libexec/homelab-host", "publish"])
        .env("DOPPLER_TOKEN", token.trim_end_matches('\n'));
    // The publisher takes this process's place, so systemd sees its exit status.
    #[cfg(unix)]
    return Err(std::os::unix::process::CommandExt::exec(&mut doppler).into());
    #[cfg(not(unix))]
    Err("publish_requires_linux".into())
}
