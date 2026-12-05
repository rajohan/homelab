//! Serialized monitoring results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum IncidentSeverity {
    Error,
    Info,
    Warning,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum IncidentState {
    Active,
    Resolved,
    Suppressed,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Incident {
    id: String,
    name: String,
    host: Option<String>,
    service: Option<String>,
    severity: IncidentSeverity,
    state: IncidentState,
    started_at: String,
    resolved_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum RuleState {
    Firing,
    Inactive,
    Pending,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum RuleHealth {
    Error,
    Healthy,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct AlertRule {
    id: String,
    name: String,
    group: String,
    state: RuleState,
    health: RuleHealth,
    last_evaluation_at: Option<String>,
    interval_seconds: i64,
    duration_seconds: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RuleInventory {
    captured_at: String,
    rules: Vec<AlertRule>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct OccurrenceCursor {
    id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    resolved_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Alerts {
    configured: bool,
    captured_at: Option<String>,
    stale: bool,
    counts: Vec<super::StateCount>,
    incidents: Vec<Incident>,
    next_sort_cursor: Option<super::TableCursor>,
    next_cursor: Option<OccurrenceCursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct BackupGroup {
    id: String,
    datastore: String,
    namespace: String,
    name: String,
    snapshot_count: i64,
    latest_at: String,
    latest_size_bytes: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Catalog {
    captured_at: String,
    groups: Vec<BackupGroup>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Verification {
    Failed,
    Unverified,
    Verified,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct BackupSnapshot {
    id: String,
    group_id: String,
    created_at: String,
    size_bytes: Option<f64>,
    protected: bool,
    verification: Verification,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct SnapshotPage {
    snapshots: Vec<BackupSnapshot>,
    next_sort_cursor: Option<super::TableCursor>,
    stale: bool,
    next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum BackupState {
    Disabled,
    Failed,
    Healthy,
    Overdue,
    Running,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Backup {
    id: String,
    host: String,
    task: String,
    state: BackupState,
    last_success_at: Option<String>,
    last_failure_at: Option<String>,
    maximum_age_seconds: Option<f64>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Protection {
    captured_at: String,
    backups: Vec<Backup>,
}
