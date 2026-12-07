use super::{Container, Metrics};
use crate::Result;
use reqwest_mcp::Client;
use serde_json::Value;
use std::{collections::BTreeMap, time::Duration};
use tokio::time::{Instant, timeout_at};

fn number(value: &Value) -> Result<f64> {
    value
        .as_f64()
        .filter(|v| v.is_finite() && *v >= 0.0)
        .ok_or_else(|| "invalid_docker_counter".into())
}

fn cpu_capacity(stats: &Value, row: &Value) -> Result<Option<f64>> {
    if !["cpu_nano", "cpu_quota", "cpu_period", "cpu_set"]
        .iter()
        .all(|key| row.get(key).is_some())
    {
        return Ok(None);
    }
    let online = &stats["cpu_stats"]["online_cpus"];
    if online.is_null() || number(online)? == 0.0 {
        return Ok(None);
    }
    let mut limit = number(online)?;
    let nano = number(&row["cpu_nano"])?;
    let quota = row["cpu_quota"]
        .as_f64()
        .filter(|v| v.is_finite() && *v >= -1.0)
        .ok_or("invalid_docker_quota")?;
    let period = number(&row["cpu_period"])?;
    if nano > 0.0 {
        limit = limit.min(nano / 1e9);
    }
    if quota > 0.0 {
        limit = limit.min(quota / if period == 0.0 { 100_000.0 } else { period });
    }
    let set = row["cpu_set"]
        .as_str()
        .filter(|s| s.len() <= 4096)
        .ok_or("invalid_docker_cpuset")?;
    if !set.is_empty() {
        limit = limit.min(crate::metrics::cpus(set)?.len() as f64);
    }
    Ok(Some(limit))
}

fn counters(stats: &Value, row: &Value) -> Result<BTreeMap<&'static str, f64>> {
    let mut values = BTreeMap::new();
    let cpu = &stats["cpu_stats"]["cpu_usage"]["total_usage"];
    if !cpu.is_null() {
        values.insert("cpu_usage_seconds_total", number(cpu)? / 1e9);
        if let Some(limit) = cpu_capacity(stats, row)? {
            values.insert("cpu_capacity_cores", limit);
        }
    }
    let memory = &stats["memory_stats"];
    if let Some(usage) = memory.get("usage") {
        let usage = number(usage)?;
        let cache = &memory["stats"];
        let inactive = cache
            .get("total_inactive_file")
            .or_else(|| cache.get("inactive_file"))
            .map(number)
            .transpose()?
            .unwrap_or_default();
        values.insert("memory_working_set_bytes", (usage - inactive).max(0.0));
        values.insert("memory_usage_bytes", usage);
        values.insert("memory_limit_bytes", number(&row["memory_limit"])?);
    }
    if cpu.is_null()
        && values
            .get("memory_usage_bytes")
            .copied()
            .unwrap_or_default()
            == 0.0
    {
        return Err("empty_docker_stats".into());
    }
    let pids = &stats["pids_stats"]["current"];
    if !pids.is_null() {
        values.insert("pids", number(pids)?);
    }
    let mode = row["network_mode"].as_str().ok_or("missing_network_mode")?;
    values.insert(
        "network_shared",
        f64::from(mode == "host" || mode.starts_with("container:")),
    );
    if let Some(nets) = stats["networks"]
        .as_object()
        .filter(|nets| !nets.is_empty())
    {
        for (key, name) in [
            ("rx_bytes", "network_rx_bytes_total"),
            ("tx_bytes", "network_tx_bytes_total"),
        ] {
            if nets.values().all(|net| !net[key].is_null()) {
                let mut total = 0.0;
                for net in nets.values() {
                    total += number(&net[key])?;
                }
                values.insert(name, total);
            }
        }
    }
    if let Some(devices) = stats["blkio_stats"]["io_service_bytes_recursive"].as_array() {
        for (op, name) in [
            ("read", "block_read_bytes_total"),
            ("write", "block_write_bytes_total"),
        ] {
            let mut total = 0.0;
            for device in devices {
                if device["op"]
                    .as_str()
                    .is_some_and(|s| s.eq_ignore_ascii_case(op))
                {
                    total += number(&device["value"])?;
                }
            }
            values.insert(name, total);
        }
    }
    Ok(values)
}

#[cfg(unix)]
fn docker_client() -> Result<Client> {
    // rustls deprecates ring for lacking post-quantum key exchange; it stays until the provider is replaced.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    Ok(Client::builder()
        .unix_socket("/var/run/docker.sock")
        .no_proxy()
        .redirect(reqwest_mcp::redirect::Policy::none())
        .timeout(Duration::from_secs(1))
        .build()?)
}

#[cfg(not(unix))]
fn docker_client() -> Result<Client> {
    Err("docker_metrics_requires_unix".into())
}

async fn read_stats(client: &Client, row: &Value) -> Result<BTreeMap<&'static str, f64>> {
    let id = row["id"]
        .as_str()
        .filter(|id| {
            (12..=64).contains(&id.len())
                && id
                    .bytes()
                    .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        })
        .ok_or("invalid_docker_id")?;
    let mut response = client
        .get(format!(
            "http://localhost/v1.47/containers/{id}/stats?stream=false&one-shot=true"
        ))
        .send()
        .await?;
    if response.status() != reqwest_mcp::StatusCode::OK {
        return Err("docker_stats_unavailable".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > 262_144 - body.len() {
            return Err("docker_stats_too_large".into());
        }
        body.extend_from_slice(&chunk);
    }
    counters(&serde_json::from_slice(&body)?, row)
}

pub(super) async fn collect(containers: &[Container], now: f64, metrics: &mut Metrics) {
    if containers.is_empty() || containers.len() > 50 {
        return;
    }
    let deadline = Instant::now() + Duration::from_secs(6);
    let client = docker_client().ok();
    let mut counts = BTreeMap::new();
    for container in containers {
        if let Some(service) = container.row["service"].as_str() {
            *counts
                .entry((container.project.as_str(), service))
                .or_insert(0u32) += 1;
        }
    }
    for container in containers {
        let Some(service) = container.row["service"].as_str() else {
            continue;
        };
        let Some(count) = counts.remove(&(container.project.as_str(), service)) else {
            continue;
        };
        let labels = &[
            ("project", container.project.as_str()),
            ("service", service),
        ];
        let mut success = false;
        if count == 1
            && let Some(client) = &client
            && Instant::now() < deadline
            && let Ok(Ok(values)) =
                timeout_at(deadline, read_stats(client, &container.row)).await
        {
            for (name, value) in values {
                metrics.emit(&format!("homelab_container_{name}"), value, labels);
            }
            metrics.emit(
                "homelab_container_last_sample_timestamp_seconds",
                now,
                labels,
            );
            success = true;
        }
        metrics.emit(
            "homelab_container_metrics_success",
            u8::from(success),
            labels,
        );
    }
}
