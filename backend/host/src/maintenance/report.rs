//! Read-only Linux observations. A missing unit or a failed probe must stay visible.
use super::{Location, SYSTEMCTL, fields, invocation, unit_name};
use crate::{Result, command};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};
use tokio::time::Instant;
use uuid::Uuid;

pub(super) struct Requirements {
    pub units: BTreeSet<String>,
    pub kernel_pending: bool,
}
impl Requirements {
    pub fn parse(output: &str) -> Result<Self> {
        let mut version = false;
        let mut kernel_pending = false;
        let mut units = BTreeSet::new();
        for line in output.lines() {
            let Some((key, value)) = line.split_once(':') else {
                continue;
            };
            let value = value.trim();
            match key {
                "NEEDRESTART-VER" => version |= !value.is_empty(),
                "NEEDRESTART-KSTA" if matches!(value, "2" | "3") => kernel_pending = true,
                "NEEDRESTART-UCSTA" if value == "2" => kernel_pending = true,
                "NEEDRESTART-SVC" => {
                    if value.is_empty()
                        || value.len() > 255
                        || value.chars().any(char::is_control)
                    {
                        return Err("invalid_service_report".into());
                    }
                    units.insert(value.to_owned());
                    if units.len() > 1024 {
                        return Err("service_report_limit".into());
                    }
                }
                _ => (),
            }
        }
        if !version {
            return Err("restart_report_incomplete".into());
        }
        Ok(Self {
            units,
            kernel_pending,
        })
    }
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Service {
    unit: String,
    invocation_id: Option<String>,
    restartable: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    aliases: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bus_recovery: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    backup_active: Option<bool>,
}
impl Service {
    fn unresolved(unit: &str, boot: Uuid) -> Self {
        let manager = unit == "systemd-manager";
        Self {
            unit: unit.to_owned(),
            invocation_id: manager.then(|| boot.simple().to_string()),
            restartable: manager,
            aliases: Vec::new(),
            bus_recovery: None,
            backup_active: None,
        }
    }
    fn from_block(block: &str) -> Option<Self> {
        let p = fields(block);
        let unit = *p.get("Id").filter(|s| unit_name(s))?;
        let invocation_id = p
            .get("InvocationID")
            .filter(|s| invocation(s))
            .map(|s| s.to_string());
        let restartable = invocation_id.is_some()
            && [
                ("LoadState", "loaded"),
                ("ActiveState", "active"),
                ("SubState", "running"),
                ("CanStart", "yes"),
                ("CanStop", "yes"),
                ("RefuseManualStart", "no"),
                ("RefuseManualStop", "no"),
            ]
            .iter()
            .all(|(key, val)| p.get(key) == Some(val))
            && p.get("Type").is_some_and(|t| !matches!(*t, "" | "oneshot"))
            && p.get("MainPID")
                .is_some_and(|pid| pid.parse::<u32>().is_ok_and(|n| n > 0));
        let aliases = p
            .get("Names")
            .into_iter()
            .flat_map(|names| names.split_whitespace())
            .filter(|s| *s != unit && unit_name(s))
            .map(str::to_owned)
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        Some(Self {
            unit: unit.into(),
            invocation_id,
            restartable,
            aliases,
            backup_active: None,
            bus_recovery: (restartable && unit == "dbus.service")
                .then_some("unavailable"),
        })
    }
}

async fn services(boot: Uuid, units: &BTreeSet<String>) -> Vec<Service> {
    let names: Vec<_> = units
        .iter()
        .map(String::as_str)
        .filter(|s| unit_name(s))
        .collect();
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut found = BTreeMap::new();
    for group in names.chunks(32) {
        let mut pending = vec![group];
        while let Some(names) = pending.pop() {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                break;
            }
            let args=["show","--all","--property=Id,Names,LoadState,ActiveState,SubState,CanStart,CanStop,RefuseManualStart,RefuseManualStop,InvocationID,Type,MainPID","--"].into_iter().chain(names.iter().copied());
            match command::capture_with_timeout(
                SYSTEMCTL,
                args,
                false,
                remaining.min(Duration::from_secs(5)),
            )
            .await
            {
                Ok((status, text)) if status.success() => {
                    for s in text.trim().split("\n\n").filter_map(Service::from_block) {
                        for name in std::iter::once(&s.unit)
                            .chain(&s.aliases)
                            .filter(|s| names.contains(&s.as_str()))
                        {
                            found.insert(name.clone(), s.clone());
                        }
                    }
                }
                _ if names.len() > 1 => {
                    let (left, right) = names.split_at(names.len() / 2);
                    pending.extend([right, left]);
                }
                _ => (),
            }
        }
    }
    let mut output = Vec::with_capacity(units.len());
    let mut seen = BTreeSet::new();
    let mut alias_bytes = 0;
    for unit in units {
        let mut s = found
            .remove(unit)
            .unwrap_or_else(|| Service::unresolved(unit, boot));
        if !seen.insert(s.unit.clone()) {
            continue;
        }
        s.aliases.truncate(64);
        let cost: usize = s.aliases.iter().map(|s| s.len() + 3).sum();
        if alias_bytes + cost <= 131072 {
            alias_bytes += cost;
        } else {
            s.aliases.clear();
        }
        output.push(s);
    }
    output
}

// Sample the bus once for all affected clients. A slow preflight must not hide
// measured restart requirements or make unrelated units ineligible.
async fn bus_status(rows: &mut [Service], deadline: Instant) {
    let mut targets: Vec<_> = rows
        .iter_mut()
        .filter(|s| s.restartable && homelab_versions::targets::main_bus_unit(&s.unit))
        .collect();
    if targets.is_empty() {
        return;
    }
    let profile = super::bus::registered_profile();
    if !matches!(profile, Ok(super::bus::Profile::Main)) {
        targets.retain(|s| s.bus_recovery.is_some());
        if targets.is_empty() {
            return;
        }
    }
    let status = tokio::time::timeout_at(
        deadline.min(Instant::now() + Duration::from_secs(12)),
        super::bus::eligibility(profile),
    )
    .await
    .unwrap_or("unavailable");
    for service in targets {
        service.bus_recovery = Some(status);
    }
}

async fn kernel_owner() -> Option<bool> {
    let (status, kind) = command::capture_with_timeout(
        "/usr/bin/systemd-detect-virt",
        ["--container"],
        false,
        Duration::from_secs(3),
    )
    .await
    .ok()?;
    match (status.code(), kind.trim()) {
        (Some(1), "none") => Some(true),
        (Some(0), s) if !s.is_empty() && s != "none" => Some(false),
        _ => None,
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    unit: Option<String>,
    #[serde(default)]
    units: BTreeSet<String>,
    full: bool,
    #[serde(default)]
    include_fleet: bool,
}

fn unit_state<'a>(
    p: &BTreeMap<&str, &'a str>,
) -> Result<(&'a str, &'static str, Option<&'a str>)> {
    let name = p
        .get("Id")
        .copied()
        .filter(|name| unit_name(name))
        .ok_or("unknown_service")?;
    let id = p
        .get("InvocationID")
        .filter(|id| !id.is_empty() && **id != "00000000000000000000000000000000")
        .copied();
    if id.is_some_and(|id| !invocation(id)) {
        return Err("invalid_invocation".into());
    }
    let active = match p.get("ActiveState").copied() {
        Some("active") if id.is_some() => "active",
        Some("inactive") => "inactive",
        _ => return Err("service_unstable".into()),
    };
    Ok((name, active, id))
}

// Match canonical names and aliases explicitly. A missing or transitioning
// service must not shift later readings or turn into a stopped service.
fn readings(
    units: &BTreeSet<String>,
    boot: Uuid,
    reboot: Option<bool>,
    data: &str,
) -> Value {
    let mut results = serde_json::Map::new();
    for block in data.trim().split("\n\n") {
        let p = fields(block);
        if p.get("LoadState") != Some(&"loaded") {
            continue;
        }
        let Ok((name, active, invocation)) = unit_state(&p) else {
            continue;
        };
        let evidence = (active == "inactive").then_some("stopped");
        let value = json!({"bootId":boot,"active":active,"invocationId":invocation,
            "canonicalUnit":name,"serviceEvidence":evidence,"rebootRequired":reboot,
            "serviceRestartRequired":null,"health":false});
        for alias in std::iter::once(name).chain(
            p.get("Names")
                .into_iter()
                .flat_map(|v| v.split_whitespace()),
        ) {
            if units.contains(alias) {
                results
                    .entry(alias.to_owned())
                    .and_modify(|prior| {
                        if prior != &value {
                            *prior = Value::Null;
                        }
                    })
                    .or_insert_with(|| value.clone());
            }
        }
    }
    Value::Object(results)
}

pub async fn inspect(req: Request) -> Result<Value> {
    if !req.units.is_empty()
        && (!req.full
            || req.unit.is_some()
            || req.include_fleet
            || req.units.len() > 100
            || req.units.iter().any(|u| !unit_name(u)))
    {
        return Err("invalid_service_selection".into());
    }
    let local = Location::Local;
    let inspection_deadline = Instant::now() + Duration::from_secs(35);
    let before = local.identity(None).await?;
    let boot = before.boot_id;
    let unit = req.unit.as_deref();
    let mut canonical = unit.map(str::to_owned);
    let (active, instance) = match unit {
        None => (None, None),
        Some("systemd-manager") => (Some("active"), Some(boot.simple().to_string())),
        Some(s) if unit_name(s) => {
            let raw = local
                .run(
                    &[
                        SYSTEMCTL,
                        "show",
                        "--property=Id,ActiveState,InvocationID",
                        "--",
                        s,
                    ],
                    8,
                )
                .await?;
            let (name, active, id) = unit_state(&fields(&raw))?;
            canonical = Some(name.into());
            (Some(active), id.map(str::to_owned))
        }
        _ => return Err("invalid_service".into()),
    };
    let mut reboot = Path::new("/var/run/reboot-required").try_exists().ok();
    let mut required = None;
    let mut evidence = None;
    let mut fleet = None;
    if active == Some("inactive") {
        evidence = Some("stopped");
    } else if req.full {
        let (source, rows) = match Path::new("/usr/sbin/needrestart").try_exists() {
            Ok(false) => ("not-installed", Vec::new()),
            _ => match local.required(25).await {
                Ok(report) => {
                    if report.kernel_pending && reboot != Some(true) {
                        reboot = kernel_owner().await;
                    }
                    let mut rows = services(boot, &report.units).await;
                    if let Some(scheduler) = rows
                        .iter_mut()
                        .find(|r| r.unit == super::physical::SCHEDULER)
                    {
                        scheduler.backup_active = tokio::time::timeout_at(
                            inspection_deadline,
                            super::physical::backup_active(),
                        )
                        .await
                        .ok()
                        .and_then(Result::ok);
                    }
                    bus_status(&mut rows, inspection_deadline).await;
                    ("measured", rows)
                }
                Err(_) => ("check-failed", Vec::new()),
            },
        };
        if let Some(name) = canonical.as_deref() {
            evidence = Some(source);
            if source == "measured" {
                required = Some(
                    rows.iter()
                        .any(|s| s.unit == name || s.aliases.iter().any(|n| n == name)),
                );
            }
        }
        if unit.is_none() || req.include_fleet {
            fleet = Some(json!({"evidence":source,"services":rows}));
        }
    }
    let mut result = json!({"serviceEvidence":evidence,"bootId":boot,"active":active,"invocationId":instance,"rebootRequired":reboot,"serviceRestartRequired":required,"health":false});
    if let Some(s) = canonical {
        result["canonicalUnit"] = s.into();
    }
    if let Some(f) = fleet {
        result["fleet"] = f;
    }
    if !req.units.is_empty() {
        let args = [
            "show",
            "--all",
            "--property=Id,Names,LoadState,ActiveState,InvocationID",
            "--",
        ]
        .into_iter()
        .chain(req.units.iter().map(String::as_str));
        // systemctl may return a non-zero status for one missing unit while
        // still providing complete blocks for the other requested units.
        let remaining = inspection_deadline.saturating_duration_since(Instant::now());
        let output = command::capture_with_timeout(
            SYSTEMCTL,
            args,
            false,
            remaining.min(Duration::from_secs(5)),
        )
        .await
        .map(|(_, text)| text)
        .unwrap_or_default();
        result["units"] = readings(&req.units, boot, reboot, &output);
        if local.identity(None).await?.boot_id != boot {
            return Err("host_boot_changed".into());
        }
    }
    Ok(result)
}

/// A package installation owns only newly required restarts in the same boot.
pub(crate) struct ServiceSnapshot {
    boot: Uuid,
    pending: BTreeMap<String, Option<String>>,
}

pub(crate) async fn service_snapshot() -> Option<ServiceSnapshot> {
    let local = Location::Local;
    let boot = local.identity(None).await.ok()?.boot_id;
    let units = local.required(25).await.ok()?.units;
    let pending = services(boot, &units)
        .await
        .into_iter()
        .map(|s| (s.unit, s.invocation_id))
        .collect();
    (local.identity(None).await.ok()?.boot_id == boot)
        .then_some(ServiceSnapshot { boot, pending })
}

pub(crate) fn service_changes(
    before: Option<ServiceSnapshot>,
    after: Option<ServiceSnapshot>,
) -> Option<Value> {
    let after = after?;
    if !after.pending.is_empty()
        && before.as_ref().is_none_or(|prev| prev.boot != after.boot)
    {
        return None;
    }
    let mut services = Vec::new();
    for (unit, invocation) in after.pending {
        let previous = before.as_ref().and_then(|s| s.pending.get(&unit));
        if previous.is_none()
            || matches!((previous, &invocation), (Some(Some(old)), Some(new)) if old != new)
        {
            services.push(json!({"unit":unit,"invocationId":invocation}));
        }
    }
    Some(json!({"bootId":after.boot, "services":services}))
}
