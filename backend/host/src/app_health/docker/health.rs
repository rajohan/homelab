use super::{Metrics, Project};
use crate::{Result, app_health::Service};
use chrono::DateTime;
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn running(row: &Value) -> bool {
    row["running"] == true
        && ["paused", "restarting", "dead"]
            .iter()
            .all(|&key| row[key] == false)
}

impl Service {
    fn observe(matches: &[&Value], now: f64) -> Result<Self> {
        let [row] = matches else {
            return Ok(Self::default());
        };
        let health = row.get("health").ok_or("missing_container_health")?;
        let started = match row["started_at"].as_str() {
            Some(s) if !s.starts_with("0001-") => {
                let micros = DateTime::parse_from_rfc3339(s)?.timestamp_micros();
                let timestamp = micros as f64 / 1_000_000.0;
                if !(0.0..=now + 300.0).contains(&timestamp) {
                    return Err("invalid_container_start_timestamp".into());
                }
                timestamp
            }
            _ => 0.0,
        };
        Ok(Self {
            present: true,
            running: running(row),
            healthcheck: !health.is_null(),
            healthy: health == "healthy",
            restarts: row["restart_count"]
                .as_u64()
                .ok_or("invalid_container_restart_count")?,
            started,
        })
    }
}

pub(super) fn render(
    project: &Project,
    rows: &[Value],
    now: f64,
    metrics: &mut Metrics,
) -> Result<()> {
    let mut groups: BTreeMap<_, Vec<_>> = project
        .services
        .iter()
        .map(|s| (s.as_str(), Vec::new()))
        .collect();
    let mut unexpected = 0;
    for row in rows {
        let service = row["service"]
            .as_str()
            .ok_or("invalid_container_identity")?;
        let Some(group) = groups.get_mut(service) else {
            unexpected += 1;
            continue;
        };
        if ["running", "paused", "restarting", "dead"]
            .iter()
            .any(|&key| !row[key].is_boolean())
            || !(row["health"].is_null()
                || matches!(
                    row["health"].as_str(),
                    Some("healthy" | "unhealthy" | "starting")
                ))
            || !row["restart_count"]
                .as_u64()
                .is_some_and(|n| n < 1_000_000_000)
        {
            return Err("invalid_container_state".into());
        }
        group.push(row);
    }
    // Finish validating the whole project before publishing any of its samples.
    let states = project
        .services
        .iter()
        .map(|s| Service::observe(&groups[s.as_str()], now))
        .collect::<Result<Vec<_>>>()?;
    let project_label = ("project", project.project.as_str());
    metrics.emit(
        "homelab_app_inventory_unexpected",
        format_args!("{:.6}", f64::from(unexpected)),
        &[project_label],
    );
    for (service, state) in project.services.iter().zip(states) {
        let namespace_ready = project
            .namespace
            .as_ref()
            .filter(|ns| ns.dependents.contains(service))
            .map(|_| {
                let rows = &groups[service.as_str()];
                matches!(rows.as_slice(), [row] if row["vpn_namespace_ready"] == true)
            });
        state.emit(metrics, &project.project, service, namespace_ready);
    }
    Ok(())
}
