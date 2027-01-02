//! Serialized work results returned by the operations service.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ResourceClass {
    Exclusive,
    HostHeavy,
    Interactive,
    Light,
    Network,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum JobState {
    Cancelled,
    Failed,
    Queued,
    Running,
    Succeeded,
    TimedOut,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Job {
    id: String,
    /// Present only in the original operator's worker activity.
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_id: Option<String>,
    action: String,
    label: String,
    resource_class: ResourceClass,
    state: JobState,
    attempt: i64,
    attempt_limit: i64,
    requested_by: String,
    created_at: String,
    started_at: Option<String>,
    finished_at: Option<String>,
    message: Option<String>,
    cancel_requested: bool,
    has_warnings: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum RestartChannel {
    Batch,
    Controller,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub(super) enum RestartState {
    Queued,
    Running,
    Succeeded,
    NeedsReview,
    Failed,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Restart {
    id: String,
    /// Present only in the original operator's worker activity.
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt_id: Option<String>,
    label: String,
    state: RestartState,
    created_at: String,
    finished_at: Option<String>,
    message: Option<String>,
    kind: RestartChannel,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Activity {
    runs: Vec<Job>,
    restarts: Vec<Restart>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct JobHistory {
    runs: Vec<Job>,
    next_cursor: Option<super::TableCursor>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Operation {
    HostRestart,
    RestartCheck,
    RestartNotStarted,
    ServiceRestart,
    Update,
    VersionCheck,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum OperationHealth {
    NotChecked,
    Passed,
    PreservedStopped,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct OperationResult {
    label: String,
    operation: Operation,
    installed: Option<String>,
    health: OperationHealth,
    reboot_required: Option<bool>,
    warnings: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct DetailedJob {
    #[serde(flatten)]
    base: Job,
    resource_keys: Vec<String>,
    timeout_ms: i64,
    retry_safe: bool,
    last_progress_at: Option<String>,
    responding: bool,
    results: Vec<OperationResult>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct RecordedEvent {
    id: String,
    actor: String,
    action: String,
    message: Option<String>,
    created_at: String,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct JobDetail {
    run: DetailedJob,
    #[serde(skip_serializing_if = "Option::is_none")]
    agent_run: Option<String>,
    events: Vec<RecordedEvent>,
    next_cursor: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum ActiveRunState {
    Queued,
    Running,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct ActiveRun {
    id: String,
    state: ActiveRunState,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct JobSchedule {
    id: String,
    action: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    follows: Option<String>,
    label: String,
    description: String,
    resource_class: ResourceClass,
    attempt_limit: i64,
    timeout_ms: i64,
    manual_run_available: bool,
    active_run: Option<ActiveRun>,
    enabled: bool,
    disable_reason: Option<String>,
    disabled_until: Option<String>,
    schedule: crate::ops::schedules::Schedule,
    next_run_at: String,
    version: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct SchedulePreview {
    occurrences: Vec<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Worker {
    id: String,
    version: String,
    heartbeat_at: String,
    started_at: String,
    capacity: i64,
    reserved_capacity: i64,
    active: i64,
    draining: bool,
    online: bool,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct WorkerControl {
    paused: bool,
    version: i64,
    updated_at: Option<String>,
    updated_by: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Workers {
    workers: Vec<Worker>,
    counts: Vec<super::StateCount>,
    control: WorkerControl,
    oldest_queued_at: Option<String>,
    failures_last_day: i64,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Severity {
    Error,
    Info,
    Success,
    Warning,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Destination {
    Alerts,
    Applications,
    Calendar,
    Infrastructure,
    Jobs,
    Mira,
    Reports,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Notification {
    id: String,
    source: String,
    title: String,
    message: String,
    severity: Severity,
    destination: Option<Destination>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    job_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    agent_run_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    report_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    restart_batch_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String")]
    calendar_event_id: Option<String>,
    created_at: String,
    read_at: Option<String>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Inbox {
    notifications: Vec<Notification>,
    next_cursor: Option<String>,
    unread_count: i64,
    read_count: i64,
    through: Option<String>,
}
