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
