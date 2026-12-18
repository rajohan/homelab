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
    /// Excludes known critical and ignored rules from the maintenance picker.
    /// The incident severity at dispatch is authoritative.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "bool")]
    deferral_candidate: Option<bool>,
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
pub(super) struct Alerts {
    configured: bool,
    captured_at: Option<String>,
    stale: bool,
    counts: Vec<super::StateCount>,
    incidents: Vec<Incident>,
    /// Global hourly counts over the preceding day, when requested on page one.
    activity: Option<Vec<IncidentHour>>,
    next_cursor: Option<super::TableCursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct IncidentHour {
    start: String,
    opened: i64,
    resolved: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct BackupGroup {
    pub(in crate::ops) id: String,
    pub(in crate::ops) datastore: String,
    pub(in crate::ops) namespace: String,
    pub(in crate::ops) name: String,
    pub(in crate::ops) snapshot_count: u32,
    pub(in crate::ops) latest_at: String,
    pub(in crate::ops) latest_size_bytes: Option<u64>,
    /// Complete catalog totals, independent of the snapshot detail cursor.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::ops) summary: Option<SnapshotSummary>,
    /// Available only for a current local group and a verified operator.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(in crate::ops) controls: Option<BackupControls>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct BackupControls {
    backup: bool,
    busy: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct SnapshotSummary {
    /// The exact matching monitoring task, only for a configured PBS target.
    pub(in crate::ops) task_id: Option<String>,
    pub(in crate::ops) verified: u32,
    pub(in crate::ops) failed: u32,
    pub(in crate::ops) protected: u32,
    pub(in crate::ops) last_verified_at: Option<String>,
    pub(in crate::ops) latest_verification: Verification,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Catalog {
    captured_at: String,
    groups: Vec<BackupGroup>,
}

#[derive(Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(in crate::ops) enum Verification {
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
    stale: bool,
    next_cursor: Option<super::TableCursor>,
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
