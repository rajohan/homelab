use super::{Metrics, Project};
use crate::Result;
use chrono::DateTime;
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn running(row: &Value) -> bool {
    row["running"] == true
        && ["paused", "restarting", "dead"]
            .iter()
            .all(|&key| row[key] == false)
}

#[derive(Default)]
struct Service {
    present: bool,
    running: bool,
    healthcheck: bool,
    healthy: bool,
    namespace_ready: bool,
    restarts: u64,
    started: f64,
}

impl Service {
    fn observe(matches: &[&Value], now: f64) -> Result<Self> {
        let [row] = matches else {
            return Ok(Self::default());
        };
        let health = row.get("health").ok_or("missing_container_health")?;
        let started = match row["started_at"].as_str() {
            Some(s) if !s.starts_with("0001-") => {
                // datetime.fromisoformat truncates the nanoseconds Docker supplies to microseconds.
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
            namespace_ready: row["vpn_namespace_ready"] == true,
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
        let labels = [project_label, ("service", service.as_str())];
        let mut emit =
            |name, value| metrics.emit(name, format_args!("{value:.6}"), &labels);
        let mut ready = state.running && (!state.healthcheck || state.healthy);
        if project
            .namespace
            .as_ref()
            .is_some_and(|ns| ns.dependents.contains(service))
        {
            emit(
                "homelab_app_vpn_namespace_ready",
                f64::from(state.namespace_ready),
            );
            ready &= state.namespace_ready;
        }
        for (name, value) in [
            ("homelab_app_expected", 1.0),
            ("homelab_app_present", f64::from(state.present)),
            ("homelab_app_running", f64::from(state.running)),
            (
                "homelab_app_healthcheck_present",
                f64::from(state.healthcheck),
            ),
            ("homelab_app_healthy", f64::from(state.healthy)),
            ("homelab_app_ready", f64::from(ready)),
            ("homelab_app_restart_count", state.restarts as f64),
            ("homelab_app_start_timestamp_seconds", state.started),
        ] {
            emit(name, value);
        }
    }
    Ok(())
}
