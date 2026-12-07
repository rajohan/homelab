//! Read the fixed log canaries from the local Loki and publish numeric metrics only.
//!
//! One fixed query per host, each bounded to one line and thirty minutes. There is no
//! authentication, remote endpoint, free query, redirect or proxy. The Loki response and
//! the errors are never printed or stored.

use crate::{
    Result,
    monitoring::{self, Output},
};
use reqwest_mcp::{Client, StatusCode, header::ACCEPT, redirect::Policy};
use serde_json::Value;
use std::{fmt::Write as _, path::Path, time::Duration};

const HOSTS: [&str; 12] = [
    "pve",
    "sentinel",
    "main",
    "adguard",
    "pbs",
    "mesh",
    "monitor",
    "homeassistant",
    "db",
    "edge",
    "nas",
    "nextcloud",
];
const MESSAGE: &str = "homelab log delivery canary v1";
const LOOKBACK: f64 = 1800.0;
const MAX_RESPONSE: usize = 65536;
const TEXTFILE: &str = "/var/lib/node_exporter/textfile_collector/log-delivery.prom";
const WORKERS: usize = 4;

fn query_url(host: &str, now: f64) -> Result<String> {
    if !now.is_finite() || now < LOOKBACK {
        return Err("invalid_canary_query".into());
    }
    let query = format!("{{host=\"{host}\",service=\"log-canary\"}} |= \"{MESSAGE}\"");
    let parameters = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("query", &query)
        .append_pair("start", &(((now - LOOKBACK) * 1e9) as i128).to_string())
        .append_pair("end", &((now * 1e9) as i128).to_string())
        .append_pair("direction", "backward")
        .append_pair("limit", "1")
        .finish();
    Ok(format!(
        "http://127.0.0.1:3100/loki/api/v1/query_range?{parameters}"
    ))
}

/// The timestamp of the newest canary, or zero for a valid empty answer. Everything else
/// is an error, so an unexpected answer never counts as a delivery.
fn parse_latest(payload: &Value, host: &str, now: f64) -> Result<f64> {
    let invalid = || "invalid_canary_response";
    let data = &payload["data"];
    let (true, Some("success"), Some("streams"), Some(results)) = (
        payload.is_object() && data.is_object(),
        payload["status"].as_str(),
        data["resultType"].as_str(),
        data["result"].as_array(),
    ) else {
        return Err(invalid().into());
    };
    let result = match results.as_slice() {
        [] => return Ok(0.0),
        [result] if result.is_object() => result,
        _ => return Err(invalid().into()),
    };
    let labels = &result["stream"];
    let (true, Some(expected), Some("log-canary"), Some([value])) = (
        labels.is_object(),
        labels["host"].as_str(),
        labels["service"].as_str(),
        result["values"].as_array().map(Vec::as_slice),
    ) else {
        return Err(invalid().into());
    };
    let (true, Some([Value::String(at), Value::String(message)])) =
        (expected == host, value.as_array().map(Vec::as_slice))
    else {
        return Err(invalid().into());
    };
    if !(1..=20).contains(&at.len())
        || !at.bytes().all(|digit| digit.is_ascii_digit())
        || message != MESSAGE
    {
        return Err(invalid().into());
    }
    let timestamp = at.parse::<u128>()? as f64 / 1e9;
    if !(now - LOOKBACK..=now + 1.0).contains(&timestamp) {
        return Err(invalid().into());
    }
    Ok(timestamp)
}

async fn latest(client: &Client, host: &str, now: f64) -> Result<f64> {
    let mut response = client
        .get(query_url(host, now)?)
        .header(ACCEPT, "application/json")
        .send()
        .await?;
    if response.status() != StatusCode::OK {
        return Err("canary_query_failed".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > MAX_RESPONSE - body.len() {
            return Err("canary_response_too_large".into());
        }
        body.extend_from_slice(&chunk);
    }
    parse_latest(&serde_json::from_slice(&body)?, host, now)
}

/// A failed query must never become a fresh delivery: it yields `None`.
async fn collect(now: f64) -> Result<Vec<Option<f64>>> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let client = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(8))
        .build()?;
    let mut workers = tokio::task::JoinSet::new();
    for worker in 0..WORKERS {
        let client = client.clone();
        workers.spawn(async move {
            let mut found = Vec::new();
            for index in (worker..HOSTS.len()).step_by(WORKERS) {
                found.push((index, latest(&client, HOSTS[index], now).await.ok()));
            }
            found
        });
    }
    let mut results = vec![None; HOSTS.len()];
    while let Some(found) = workers.join_next().await {
        for (index, value) in found? {
            results[index] = value;
        }
    }
    Ok(results)
}

fn render(results: &[Option<f64>], completed: f64) -> String {
    type Family = (&'static str, &'static str, fn(Option<f64>, f64) -> f64);
    let families: [Family; 4] = [
        (
            "query_success",
            "The bounded local Loki query returned a valid response.",
            |latest, _| f64::from(u8::from(latest.is_some())),
        ),
        (
            "canary_present",
            "A fixed canary is indexed within the last thirty minutes.",
            |latest, _| f64::from(u8::from(latest.is_some_and(|at| at > 0.0))),
        ),
        (
            "last_seen_timestamp_seconds",
            "Timestamp of newest indexed canary; zero when absent or query failed.",
            |latest, _| latest.unwrap_or(0.0),
        ),
        (
            "age_seconds",
            "Indexed canary age; thirty-minute lower bound when absent or query failed.",
            |latest, completed| match latest {
                Some(at) if at > 0.0 => (completed - at).max(0.0),
                _ => LOOKBACK,
            },
        ),
    ];
    let mut text = String::new();
    for (suffix, help, value) in families {
        let name = format!("homelab_log_delivery_{suffix}");
        let _ = writeln!(text, "# HELP {name} {help}\n# TYPE {name} gauge");
        for (host, latest) in HOSTS.iter().zip(results) {
            // source_host does not collide with the host label of the scrape, monitor.
            let _ = writeln!(
                text,
                "{name}{{source_host=\"{host}\"}} {:.6}",
                value(*latest, completed)
            );
        }
    }
    let all = u8::from(results.iter().all(Option::is_some));
    let _ = write!(
        text,
        "# HELP homelab_log_delivery_collector_success All expected Loki queries completed successfully.\n\
         # TYPE homelab_log_delivery_collector_success gauge\n\
         homelab_log_delivery_collector_success {all}\n\
         # HELP homelab_log_delivery_last_run_timestamp_seconds Last completed collector batch, Unix time.\n\
         # TYPE homelab_log_delivery_last_run_timestamp_seconds gauge\n\
         homelab_log_delivery_last_run_timestamp_seconds {completed:.6}\n"
    );
    text
}

pub(super) async fn run_verb(options: &[String]) -> Result<()> {
    let output = match options {
        [] => TEXTFILE,
        [option, path] if option == "--output" => path,
        [option] if option.starts_with("--output=") => &option["--output=".len()..],
        _ => return Err("invalid_log_delivery_option".into()),
    };
    let output = Path::new(output);
    let results = collect(monitoring::unix_time()?).await?;
    let text = render(&results, monitoring::unix_time()?);
    if output.file_name() != Path::new(TEXTFILE).file_name() {
        return Err("unexpected_output_target".into());
    }
    monitoring::publish(
        output,
        text.as_bytes(),
        &Output {
            prefix: ".log-delivery-",
            mode: 0o644,
            root_directory: false,
            forbidden: 0o002,
        },
    )
}
