use crate::ops::metrics::Labels;
use crate::{Error, ops::http::failed};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;

#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "camelCase")]
pub(super) enum Kind {
    Host,
    Application,
    Service,
    Storage,
    DiskHealth,
    Network,
    Filesystem,
}
pub(super) const KINDS: [Kind; 7] = [
    Kind::Host,
    Kind::Application,
    Kind::Service,
    Kind::Storage,
    Kind::DiskHealth,
    Kind::Network,
    Kind::Filesystem,
];
impl Kind {
    pub fn key(self) -> &'static str {
        match self {
            Self::Host => "host",
            Self::Application => "application",
            Self::Service => "service",
            Self::Storage => "storage",
            Self::DiskHealth => "diskHealth",
            Self::Network => "network",
            Self::Filesystem => "filesystem",
        }
    }
    pub fn group(self) -> &'static str {
        match self {
            Self::Host => "hosts",
            Self::Application => "applications",
            Self::Service => "services",
            Self::Storage => "storage",
            Self::DiskHealth => "diskHealth",
            Self::Network => "networks",
            Self::Filesystem => "filesystems",
        }
    }
}
#[derive(Clone)]
pub(super) struct Signal {
    pub name: &'static str,
    pub labels: Labels,
}
impl Signal {
    fn new(name: &'static str, labels: &[(&str, &str)]) -> Self {
        Self {
            name,
            labels: labels
                .iter()
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .collect(),
        }
    }
    fn selector(&self) -> String {
        let dimensions = self
            .labels
            .iter()
            .map(|(k, v)| format!("{k}={}", json!(v)))
            .collect::<Vec<_>>()
            .join(",");
        format!("{}{{{dimensions}}}", self.name)
    }
    fn reading(&self) -> String {
        let latest = format!("last_over_time({}[1m])", self.selector());
        format!("(min({latest}) and (count({latest}) == 1))")
    }
}
#[derive(Clone)]
pub(super) struct Source {
    pub measure: &'static str,
    pub signals: Vec<Signal>,
    pub guards: Vec<Signal>,
    pub freshness: Option<Signal>,
    pub inverted: bool,
    pub exporter: Option<String>,
}
impl Source {
    pub fn identity(&self) -> String {
        self.signals[0].selector()
    }
    pub fn resolve(&self, instance: &str) -> Self {
        let mut source = self.clone();
        source.exporter = None;
        source.signals[0]
            .labels
            .insert("instance".into(), instance.into());
        source
    }
    pub fn expression(&self) -> String {
        let mut components = self.signals.iter().map(Signal::reading).collect::<Vec<_>>();
        if self.inverted {
            components[0] = format!("(1 - {})", components[0]);
        }
        let mut q = components.join(" * ");
        for gate in &self.guards {
            q = format!("({q}) and ({} == 1)", gate.reading());
        }
        if let Some(time) = &self.freshness {
            let age = format!("(time() - {})", time.reading());
            q = format!("({q}) and ({age} < 180) and ({age} >= -60)");
        }
        q
    }
    pub fn measured(
        &self,
        mut read: impl FnMut(&Signal) -> Option<f64>,
        at: i64,
    ) -> Option<i32> {
        if self.exporter.is_some() || self.guards.iter().any(|g| read(g) != Some(1.0)) {
            return None;
        }
        if let Some(s) = &self.freshness
            && !(-60.0..180.0).contains(&(at as f64 - read(s)?))
        {
            return None;
        }
        let mut healthy = true;
        for s in &self.signals {
            let v = read(s)?;
            if !matches!(v, 0.0 | 1.0) {
                return None;
            }
            healthy &= v == if self.inverted { 0.0 } else { 1.0 };
        }
        Some(i32::from(healthy))
    }
}
fn source(measure: &'static str, signals: Vec<Signal>, guards: Vec<Signal>) -> Source {
    Source {
        measure,
        signals,
        guards,
        inverted: false,
        freshness: None,
        exporter: None,
    }
}
pub(super) fn build(kind: Kind, row: &Value) -> Result<Source, Error> {
    let field = |key: &str| {
        row[key]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or_else(failed)
    };
    let up = |host: &str, job: &str| Signal::new("up", &[("host", host), ("job", job)]);
    let pve = |measure, instance: &str, id: &str| {
        source(
            measure,
            vec![Signal::new("pve_up", &[("instance", instance), ("id", id)])],
            vec![Signal::new("up", &[("instance", instance), ("job", "pve")])],
        )
    };
    Ok(match kind {
        Kind::Host => {
            if let (Ok(instance), Ok(id)) = (field("pveInstance"), field("guestId")) {
                pve("Proxmox reports this resource running", instance, id)
            } else {
                source(
                    "Node exporter reachable",
                    vec![up(field("host")?, "node")],
                    vec![],
                )
            }
        }
        Kind::Application => {
            let h = field("host")?;
            let labels = [
                ("host", h),
                ("project", field("project")?),
                ("service", field("name")?),
            ];
            let app = |name| Signal::new(name, &labels);
            let mut s = source(
                "Application present, running and ready",
                vec![
                    app("homelab_app_ready"),
                    app("homelab_app_present"),
                    app("homelab_app_running"),
                ],
                vec![
                    up(h, "node"),
                    app("homelab_app_expected"),
                    Signal::new("homelab_app_collector_success", &[("host", h)]),
                ],
            );
            s.freshness = Some(Signal::new(
                "homelab_app_last_run_timestamp_seconds",
                &[("host", h)],
            ));
            s
        }
        Kind::Service => {
            let h = field("host")?;
            let name = field("name")?;
            match field("kind")? {
                "probe" => source(
                    "End-to-end check successful",
                    vec![Signal::new("probe_success", &[("check", name)])],
                    vec![Signal::new("up", &[("check", name)])],
                ),
                "exporter" => {
                    let identity: Vec<String> =
                        serde_json::from_str(field("id")?).map_err(|_| failed())?;
                    let mut s =
                        source("Metrics exporter reachable", vec![up(h, name)], vec![]);
                    s.exporter = Some(identity.get(3).ok_or_else(failed)?.clone());
                    s
                }
                "service" => source(
                    "System service active",
                    vec![Signal::new(
                        "node_systemd_unit_state",
                        &[("host", h), ("name", name), ("state", "active")],
                    )],
                    vec![up(h, "node")],
                ),
                _ => return Err(failed()),
            }
        }
        Kind::Storage => {
            let pair: [String; 2] =
                serde_json::from_str(field("id")?).map_err(|_| failed())?;
            pve("Proxmox storage pool available", &pair[0], &pair[1])
        }
        Kind::DiskHealth | Kind::Network => {
            let host = field("host")?;
            let labels = [("host", host), ("device", field("device")?)];
            let (description, metric, job) = if matches!(kind, Kind::Network) {
                ("Network interface link up", "node_network_up", "node")
            } else {
                (
                    "Disk passes SMART health checks",
                    "smartctl_device_smart_status",
                    "smartctl",
                )
            };
            source(
                description,
                vec![Signal::new(metric, &labels)],
                vec![up(host, job)],
            )
        }
        Kind::Filesystem => {
            let host = field("host")?;
            let device = field("device")?;
            let identity: Vec<String> =
                serde_json::from_str(field("id")?).map_err(|_| failed())?;
            if device == "Home Assistant System Monitor"
                && let Some(entity) = identity
                    .get(1)
                    .filter(|s| s.starts_with("sensor.system_monitor_disk_use_"))
            {
                let sensor = |e: &str| {
                    Signal::new(
                        "homeassistant_entity_available",
                        &[("host", host), ("entity", e)],
                    )
                };
                source(
                    "Both capacity sensors available",
                    vec![
                        sensor(entity),
                        sensor(&entity.replacen("_use_", "_free_", 1)),
                    ],
                    vec![up(host, "homeassistant")],
                )
            } else {
                let mut s = source(
                    "Filesystem statistics readable",
                    vec![Signal::new(
                        "node_filesystem_device_error",
                        &[
                            ("host", host),
                            ("device", device),
                            ("mountpoint", field("mount")?),
                            ("fstype", field("type")?),
                        ],
                    )],
                    vec![up(host, "node")],
                );
                s.inverted = true;
                s
            }
        }
    })
}

type Projection = BTreeMap<Vec<String>, Option<f64>>;

/// Each label projection is indexed once. Duplicate measurements make the resource unknown.
pub(super) struct Index<'a> {
    rows: &'a [super::super::metrics::Sample],
    shapes: BTreeMap<(&'static str, Vec<String>), Projection>,
}
impl<'a> Index<'a> {
    pub fn new(rows: &'a [super::super::metrics::Sample]) -> Self {
        Self {
            rows,
            shapes: BTreeMap::new(),
        }
    }
    pub fn read(&mut self, s: &Signal) -> Option<f64> {
        let dimensions = s.labels.keys().cloned().collect::<Vec<_>>();
        let lookup = s.labels.values().cloned().collect::<Vec<_>>();
        self.shapes
            .entry((s.name, dimensions.clone()))
            .or_insert_with(|| {
                let mut index = BTreeMap::new();
                for row in self.rows {
                    if row.metric.get("__name__").is_none_or(|n| n != s.name) {
                        continue;
                    }
                    let Some(key) = dimensions
                        .iter()
                        .map(|d| row.metric.get(d).cloned())
                        .collect::<Option<Vec<_>>>()
                    else {
                        continue;
                    };
                    index
                        .entry(key)
                        .and_modify(|v| *v = None)
                        .or_insert_with(|| {
                            row.value.1.parse::<f64>().ok().filter(|n| n.is_finite())
                        });
                }
                index
            })
            .get(&lookup)
            .copied()
            .flatten()
    }
}
