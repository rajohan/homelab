use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Value, json};
use uuid::Uuid;

use super::page::Cursor as TableCursor;
use crate::mcp::serialized_schema as shape;

#[derive(Serialize, serde::Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Observation<T> {
    value: T,
    captured_at: String,
    fresh: bool,
}

#[derive(Serialize, serde::Deserialize, JsonSchema)]
struct Snapshot<T> {
    configured: bool,
    inventory: Option<T>,
    stale: bool,
}

#[derive(Serialize, serde::Deserialize, JsonSchema)]
struct StateCount {
    state: String,
    count: i64,
}

#[derive(Serialize, JsonSchema)]
struct RecordId {
    id: Uuid,
}
pub(super) fn id(id: Uuid) -> Value {
    json!(RecordId { id })
}

#[derive(Serialize, JsonSchema)]
struct OkReceipt {
    ok: bool,
}
pub(super) fn ok() -> Value {
    json!(OkReceipt { ok: true })
}

#[derive(Serialize, JsonSchema)]
pub(super) struct BatchReceipt {
    pub id: Uuid,
    pub ids: Vec<Uuid>,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct Acknowledged {
    pub affected: usize,
    pub remaining: bool,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct PolicyChange<T> {
    pub updated: T,
}

#[derive(Serialize, JsonSchema)]
pub(super) struct PublicationReceipt {
    pub accepted: bool,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct SourceCapture {
    pub publisher: Uuid,
    pub captured_at: Option<DateTime<Utc>>,
}

pub(in crate::ops) mod applications;
pub(in crate::ops) mod infrastructure;
pub(in crate::ops) mod logs;
mod maintenance;
pub(in crate::ops) mod monitoring;
mod releases;
pub(in crate::ops) mod security;
pub(in crate::ops) mod updates;
mod work;

pub(crate) fn host_row_schema() -> Value {
    shape::<infrastructure::Host>()
}

pub(crate) fn backup_row_schema() -> Value {
    shape::<monitoring::Backup>()
}

pub(crate) fn output_schema(name: &str) -> Option<Value> {
    Some(match name {
        "ops_backups_preview" => shape::<super::BackupPreview>(),
        "ops_workspace_views" | "ops_workspace_saveViews" => {
            shape::<super::views::SavedViews>()
        }
        "ops_workspace_changes" => shape::<super::workspace::Timeline>(),
        "ops_workspace_incident" => shape::<super::workspace::History>(),
        "ops_alerts_recurring" => shape::<Vec<super::workspace::Repeat>>(),
        "ops_workspace_search" => shape::<Vec<super::workspace::Match>>(),
        "ops_releases_deployment_policy"
        | "ops_releases_deployment_pause"
        | "ops_schedules_update"
        | "ops_schedules_setEnabled"
        | "ops_jobs_cancel"
        | "ops_notifications_acknowledge"
        | "ops_worker_setPaused" => shape::<OkReceipt>(),
        "ops_releases_deployment_stopMira"
        | "ops_releases_deployment_request"
        | "ops_releases_deployment_cancel"
        | "ops_backups_request"
        | "ops_security_control"
        | "ops_security_observe"
        | "ops_applications_request"
        | "ops_maintenance_request"
        | "ops_maintenance_restartAll"
        | "ops_updates_request"
        | "ops_updates_configurationRequest"
        | "ops_updates_check"
        | "ops_updates_prepare"
        | "ops_jobs_run"
        | "ops_notifications_publish" => shape::<RecordId>(),
        "ops_updates_batchRequest" => shape::<BatchReceipt>(),
        "ops_updates_policy" => shape::<PolicyChange<bool>>(),
        "ops_updates_policyGroup" => shape::<PolicyChange<u32>>(),
        "ops_updates_sourceCapture" => shape::<SourceCapture>(),
        "ops_updates_publish" => shape::<PublicationReceipt>(),
        "ops_notifications_acknowledgeBatch" => shape::<Acknowledged>(),
        // SQL-backed operational reads.
        "ops_alerts_occurrence" => shape::<Option<monitoring::Incident>>(),
        "ops_alerts_rules" => shape::<Snapshot<monitoring::RuleInventory>>(),
        "ops_alerts_list" => shape::<monitoring::Alerts>(),
        "ops_security_overview" => shape::<security::Overview>(),
        "ops_security_requests" => shape::<homelab_versions::edge_requests::Page>(),
        "ops_security_router" => shape::<super::logs::unifi::Report>(),
        "ops_backups_recovery" => shape::<Vec<super::recovery::Readiness>>(),
        "ops_backups_catalog" => shape::<Snapshot<monitoring::Catalog>>(),
        "ops_backups_snapshots" => shape::<monitoring::SnapshotPage>(),
        "ops_backups_inventory" => shape::<Snapshot<monitoring::Protection>>(),
        "ops_infrastructure_availability" => crate::ops::availability::output_schema(),
        "ops_infrastructure_applicationHistory" => {
            shape::<infrastructure::ResourceHistory>()
        }
        "ops_infrastructure_summary" => {
            shape::<Option<infrastructure::InfrastructureSummary>>()
        }
        "ops_infrastructure_capacity" => shape::<super::capacity::Forecast>(),
        "ops_infrastructure_impact" => shape::<super::impact::Impact>(),
        "ops_infrastructure_inventory" => shape::<infrastructure::Infrastructure>(),
        "ops_infrastructure_history" => shape::<infrastructure::ResourceHistory>(),
        "ops_infrastructure_powerHistory" => shape::<infrastructure::PowerHistory>(),
        "ops_applications_logs" => shape::<applications::LogPage>(),
        "ops_logs_query" => shape::<logs::Page>(),
        "ops_logs_sources" => shape::<logs::Sources>(),
        "ops_applications_inventory" => shape::<applications::Applications>(),
        "ops_maintenance_controllerStatus" => {
            shape::<Option<maintenance::ControllerStatus>>()
        }
        "ops_maintenance_batchStatus" => shape::<Option<maintenance::RestartBatch>>(),
        "ops_maintenance_plans" => crate::ops::maintenance::plans_schema(),
        "ops_jobs_activity" => shape::<work::Activity>(),
        "ops_jobs_list" => shape::<work::JobHistory>(),
        "ops_jobs_detail" => shape::<work::JobDetail>(),
        "ops_schedules_list" => shape::<Vec<work::JobSchedule>>(),
        "ops_schedules_preview" => shape::<work::SchedulePreview>(),
        "ops_worker_overview" => shape::<work::Workers>(),
        "ops_notifications_restartBatch" => shape::<Option<maintenance::RestartBatch>>(),
        "ops_notifications_phone" | "ops_notifications_setPhone" => {
            shape::<super::delivery::Phone>()
        }
        "ops_notifications_list" => shape::<work::Inbox>(),
        "ops_releases_deployment_overview" => shape::<releases::Deployments>(),
        "ops_releases_dependencies" => shape::<releases::Dependencies>(),
        "ops_releases_overview" => shape::<releases::Releases>(),
        "ops_updates_plan" => shape::<updates::UpdatePlan>(),
        "ops_updates_batchPlan" => crate::ops::updates::batch_plan_schema(),
        "ops_updates_policies" => shape::<Vec<crate::ops::updates::policies::Policy>>(),
        "ops_updates_inventory" => shape::<Vec<updates::UpdateSource>>(),
        "ops_updates_list" => shape::<updates::Updates>(),
        "ops_updates_configuration" => shape::<Vec<updates::HostConfiguration>>(),
        _ => return None,
    })
}
