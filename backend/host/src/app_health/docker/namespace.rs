use super::{Namespace, docker_id, health::running, inspect};
use crate::Result;
use serde_json::Value;
use std::{fs, path::PathBuf};
use tokio::time::Instant;

fn network_namespace(row: &Value) -> Result<PathBuf> {
    let pid = row["pid"]
        .as_u64()
        .filter(|pid| *pid > 0)
        .ok_or("invalid_container_pid")?;
    let ns = fs::read_link(format!("/proc/{pid}/ns/net"))?;
    let number = ns
        .to_str()
        .and_then(|s| s.strip_prefix("net:[")?.strip_suffix(']'));
    if !number.is_some_and(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())) {
        return Err("invalid_container_network_namespace".into());
    }
    Ok(ns)
}

pub(super) async fn observe(
    project: &str,
    rows: &mut [Value],
    policy: &Namespace,
    deadline: Instant,
) {
    let dependent = |row: &Value| {
        policy
            .dependents
            .iter()
            .any(|s| row["service"] == s.as_str())
    };
    for row in rows.iter_mut().filter(|row| dependent(row)) {
        row["vpn_namespace_ready"] = false.into();
    }
    let mut providers = rows
        .iter()
        .filter(|row| row["service"] == policy.provider.as_str());
    let Some(provider) = providers.next() else {
        return;
    };
    let Some(id) = provider["id"].as_str() else {
        return;
    };
    if providers.next().is_some()
        || id.len() != 64
        || !docker_id(id)
        || !running(provider)
        || provider["health"] != "healthy"
    {
        return;
    }
    let Ok(namespace) = network_namespace(provider) else {
        return;
    };
    let mode = format!("container:{id}");
    let attached: Vec<_> = rows
        .iter()
        .enumerate()
        .filter_map(|(i, row)| {
            (dependent(row)
                && running(row)
                && row["network_mode"] == mode.as_str()
                && network_namespace(row).is_ok_and(|ns| ns == namespace))
            .then_some(i)
        })
        .collect();

    // A provider may restart while the dependents are inspected. Re-read the single
    // current provider and its kernel namespace before reporting any attachment.
    let Ok(current) = inspect(
        project,
        Some(&policy.provider),
        super::Details::Namespace,
        deadline,
    )
    .await
    else {
        return;
    };
    let [current] = current.as_slice() else {
        return;
    };
    if current["service"] != policy.provider.as_str()
        || !running(current)
        || current["health"] != "healthy"
        || ["id", "pid", "started_at"]
            .iter()
            .any(|&key| current[key] != provider[key])
        || !network_namespace(current).is_ok_and(|ns| ns == namespace)
    {
        return;
    }
    for i in attached {
        rows[i]["vpn_namespace_ready"] = true.into();
    }
}
