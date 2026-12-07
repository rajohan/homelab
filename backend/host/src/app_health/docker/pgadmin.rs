use super::run;
use crate::{Result, app_health::native};
use chrono::DateTime;
use reqwest_mcp::{Client, StatusCode, redirect::Policy};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    net::SocketAddr,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::Instant;

const PROPERTIES: &str = "--property=LoadState,ActiveState,SubState,MainPID,NRestarts,ActiveEnterTimestampMonotonic";

async fn ping(address: SocketAddr) -> Result<bool> {
    // rustls deprecates ring for lacking post-quantum key exchange; it stays until the provider is replaced.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let timeout = Duration::from_secs(3);
    let mut response = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .connect_timeout(timeout)
        .read_timeout(timeout)
        .build()?
        .get(format!("http://{address}/misc/ping"))
        .send()
        .await?;
    if response.status() != StatusCode::OK {
        return Ok(false);
    }
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len();
        if size > 1024 {
            return Ok(false);
        }
    }
    Ok(true)
}

pub(super) async fn rows(
    service: &str,
    address: SocketAddr,
    deadline: Instant,
) -> Result<Vec<Value>> {
    let text = run(
        "/usr/bin/systemctl",
        &["show", "homelab-pgadmin.service", PROPERTIES],
        deadline,
    )
    .await?;
    let fields: BTreeMap<_, _> = text
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect();
    if fields.get("LoadState") != Some(&"loaded") {
        return Ok(Vec::new());
    }
    let number = |key| fields.get(key).copied().unwrap_or("0").parse::<i64>();
    let running = fields.get("ActiveState") == Some(&"active")
        && fields.get("SubState") == Some(&"running")
        && number("MainPID")? > 0;
    let healthy = running && ping(address).await.unwrap_or(false);
    let entered = number("ActiveEnterTimestampMonotonic")?;
    let started = if entered > 0 {
        let wall = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
        let started = wall - native::monotonic()? + entered as f64 / 1e6;
        DateTime::from_timestamp_micros((started * 1e6).round_ties_even() as i64)
            .ok_or("invalid_pgadmin_start_timestamp")?
            .to_rfc3339()
    } else {
        "0001-01-01T00:00:00Z".into()
    };
    Ok(vec![json!({
        "service":service, "running":running, "paused":false,
        "restarting":fields.get("SubState")==Some(&"auto-restart"), "dead":false,
        "health": if healthy {"healthy"}else{"unhealthy"},
        "restart_count":number("NRestarts")?, "started_at":started,
    })])
}
