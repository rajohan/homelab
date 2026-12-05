use super::{App, Fields, Result};
use std::{collections::BTreeMap, fmt::Write};

/// A process-based application is ready when all its required daemons are running.
/// Missing observations stay unknown even if the resource sample succeeded.
pub(super) fn write(
    out: &mut String,
    app: &App,
    states: &BTreeMap<&str, Fields>,
    labels: &str,
    boot_epoch: f64,
) -> Result<()> {
    writeln!(out, "homelab_app_expected{{{labels}}} 1")?;
    writeln!(out, "homelab_app_healthcheck_present{{{labels}}} 0")?;
    let mut present = true;
    let mut running = true;
    let mut restarts = Some(0_u64);
    let mut last_start = Some(0_u64);
    for (name, _) in app.units.iter().filter(|(_, required)| **required) {
        let Some(unit) = states.get(name.as_str()) else {
            return Ok(());
        };
        let (Some(load), Some(active), Some(sub)) = (
            unit.get("LoadState"),
            unit.get("ActiveState"),
            unit.get("SubState"),
        ) else {
            return Ok(());
        };
        present &= *load == "loaded";
        running &= *active == "active" && *sub == "running";
        let number = |key: &str| unit.get(key)?.parse::<u64>().ok();
        restarts = restarts.and_then(|n| n.checked_add(number("NRestarts")?));
        last_start = last_start.and_then(|n| {
            Some(n.max(number("ActiveEnterTimestampMonotonic").filter(|t| *t > 0)?))
        });
    }
    for (name, value) in [
        ("present", present),
        ("running", running),
        ("ready", present && running),
    ] {
        writeln!(out, "homelab_app_{name}{{{labels}}} {}", u8::from(value))?;
    }
    if let Some(count) = restarts {
        writeln!(out, "homelab_app_restart_count{{{labels}}} {count}")?;
    }
    if let Some(start) = last_start.filter(|_| present && running) {
        writeln!(
            out,
            "homelab_app_start_timestamp_seconds{{{labels}}} {:.6}",
            boot_epoch + start as f64 / 1e6
        )?;
    }
    Ok(())
}
