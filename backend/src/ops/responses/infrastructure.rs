//! Serialized infrastructure results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Point {
    pub(in crate::ops) time: f64,
    pub(in crate::ops) value: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Series {
    pub(in crate::ops) key: String,
    pub(in crate::ops) label: String,
    pub(in crate::ops) points: Vec<Point>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct ResourceHistory {
    pub(in crate::ops) captured_at: String,
    pub(in crate::ops) cpu: Vec<Series>,
    pub(in crate::ops) memory: Vec<Series>,
    pub(in crate::ops) network: Vec<Series>,
    pub(in crate::ops) disk: Vec<Series>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct PowerHistory {
    pub(in crate::ops) captured_at: String,
    pub(in crate::ops) charge: Vec<Series>,
    pub(in crate::ops) runtime: Vec<Series>,
    pub(in crate::ops) load: Vec<Series>,
    pub(in crate::ops) voltage: Vec<Series>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct InfrastructureSummary {
    captured_at: String,
    reachable_targets: i64,
    total_targets: i64,
    firing_alerts: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ResourceKind {
    Container,
    Host,
    Node,
    Vm,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Health {
    Healthy,
    Stopped,
    Unhealthy,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum MemorySource {
    Guest,
    Hypervisor,
    Unavailable,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Host {
    id: String,
    name: String,
    kind: ResourceKind,
    node: Option<String>,
    guest_id: Option<String>,
    host: Option<String>,
    pve_instance: Option<String>,
    state: Health,
    cpu_percent: Option<f64>,
    cores: Option<f64>,
    memory_used: Option<f64>,
    memory_total: Option<f64>,
    allocated_memory: Option<f64>,
    memory_source: MemorySource,
    swap_used: Option<f64>,
    swap_total: Option<f64>,
    load: Vec<Option<f64>>,
    uptime: Option<f64>,
    provisioned_disk: Option<f64>,
    guest_metrics_available: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    guest_metrics_configured: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Filesystem {
    id: String,
    host: String,
    mount: String,
    device: String,
    r#type: String,
    size: Option<f64>,
    used: Option<f64>,
    available: Option<f64>,
    read_only: Option<bool>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Network {
    id: String,
    host: String,
    device: String,
    r#virtual: bool,
    up: Option<bool>,
    speed: Option<f64>,
    receive: Option<f64>,
    transmit: Option<f64>,
    errors: Option<f64>,
    drops: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Disk {
    id: String,
    host: String,
    device: String,
    read: Option<f64>,
    write: Option<f64>,
    operations: Option<f64>,
    busy_percent: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Storage {
    id: String,
    name: String,
    node: String,
    r#type: String,
    state: Health,
    size: Option<f64>,
    used: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ResourceSource {
    Container,
    Native,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Resources {
    sampled_at: f64,
    cpu_percent: Option<f64>,
    memory_used: Option<f64>,
    memory_limit: Option<f64>,
    memory_capacity: Option<f64>,
    pids: Option<f64>,
    network_shared: bool,
    receive: Option<f64>,
    transmit: Option<f64>,
    read: Option<f64>,
    write: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Application {
    id: String,
    host: String,
    project: String,
    name: String,
    state: Health,
    restarts: Option<f64>,
    started_at: Option<f64>,
    healthcheck: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ResourceSource")]
    resource_source: Option<ResourceSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Resources")]
    resources: Option<Resources>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ServiceKind {
    Exporter,
    Probe,
    Service,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Service {
    id: String,
    host: String,
    name: String,
    kind: ServiceKind,
    state: Health,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "ProbeObservation")]
    probe: Option<ProbeObservation>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct ProbeObservation {
    scrape_ok: Option<bool>,
    duration_seconds: Option<f64>,
    http_status: Option<u16>,
    certificate_expires_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct DiskHealth {
    id: String,
    host: String,
    device: String,
    state: Health,
    temperature: Option<f64>,
    wear_percent: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Ups {
    id: String,
    host: String,
    state: Health,
    on_battery: Option<bool>,
    low_battery: Option<bool>,
    forced_shutdown: Option<bool>,
    charge: Option<f64>,
    runtime: Option<f64>,
    load: Option<f64>,
    input_voltage: Option<f64>,
    battery_voltage: Option<f64>,
    nominal_power: Option<f64>,
    charge_low: Option<f64>,
    runtime_low: Option<f64>,
    transfer_low: Option<f64>,
    transfer_high: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Inventory {
    captured_at: String,
    hosts: Vec<Host>,
    filesystems: Vec<Filesystem>,
    networks: Vec<Network>,
    disks: Vec<Disk>,
    storage: Vec<Storage>,
    applications: Vec<Application>,
    services: Vec<Service>,
    disk_health: Vec<DiskHealth>,
    power: Vec<Ups>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Infrastructure {
    configured: bool,
    inventory: Option<Inventory>,
}
