// Keep admission and schedule visibility on the same snapshot of worker registrations.
macro_rules! with_worker_catalog {
    ($query:literal) => {
        concat!(
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/src/ops/worker_catalog.sql"
            )),
            $query
        )
    };
}

mod activity;
mod alerts;
mod applications;
mod availability;
pub(crate) mod dependencies;
mod history;
mod host;
pub(crate) mod http;
mod inbox;
mod inventory;
mod jobs;
mod logs;
pub(crate) mod maintenance;
mod metrics;
pub(crate) mod page;
pub(crate) mod projection;
mod registry;
mod responses;
pub(crate) use responses::{backup_row_schema, host_row_schema, output_schema};
pub(crate) mod releases;
pub(crate) mod runtime;
pub(crate) mod schedules;
mod snapshots;
mod updates;
mod worker;

pub(crate) use inbox::{Publication, publish_notification};

use crate::Error;
use rmcp::model::Tool;
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use uuid::Uuid;

pub(crate) fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}

const TOOLS: &[(&str, &str, &str)] = &[
    (
        "ops_releases_overview",
        "updates:read",
        "Read deployed versions, observed identity service versions and the latest release evidence.",
    ),
    (
        "ops_releases_deployment_overview",
        "updates:read",
        "Read prepared release versions, maintenance policies and recent deployment outcomes.",
    ),
    (
        "ops_releases_deployment_policy",
        "updates:configure",
        "Set the confirmed deployment scope and daily maintenance window.",
    ),
    (
        "ops_releases_deployment_pause",
        "updates:configure",
        "Pause or resume the target's automatic release policy.",
    ),
    (
        "ops_releases_deployment_stopMira",
        "updates:apply",
        "Stop the confirmed unresponsive Mira executor before preparing a release again.",
    ),
    (
        "ops_releases_deployment_request",
        "updates:apply",
        "Confirm the prepared release and wait for active work to finish before deployment.",
    ),
    (
        "ops_releases_deployment_cancel",
        "updates:apply",
        "Cancel a deployment that is still waiting to start.",
    ),
    (
        "ops_applications_request",
        "jobs:run",
        "Start, stop or restart the confirmed container or Compose project.",
    ),
    (
        "ops_applications_inventory",
        "applications:read",
        "Read managed containers and Compose projects from the current host allowlist.",
    ),
    (
        "ops_applications_logs",
        "applications:logs",
        "Read a managed container's log history using its configured selectors.",
    ),
    (
        "ops_logs_sources",
        "logs:read",
        "List the hosts and services that sent log lines in the last seven days.",
    ),
    (
        "ops_logs_query",
        "logs:read",
        "Read collected log lines by host, service, level, text or event identifier.",
    ),
    (
        "ops_maintenance_request",
        "maintenance:restart",
        "Start the operator-confirmed restart for a host or service at its reviewed revision.",
    ),
    (
        "ops_maintenance_restartAll",
        "maintenance:restart",
        "Confirm the exact set of required service restarts across monitored hosts.",
    ),
    (
        "ops_maintenance_plans",
        "updates:read",
        "Read current host and service restart plans and the evidence used for confirmation.",
    ),
    (
        "ops_maintenance_controllerStatus",
        "updates:read",
        "Read the current controller restart or one of your own restart receipts.",
    ),
    (
        "ops_maintenance_batchStatus",
        "updates:read",
        "Read service restart counts and the progress of a selected batch.",
    ),
    (
        "ops_notifications_restartBatch",
        "notifications:read",
        "Read restart results linked to a notification in your inbox. Also requires update read access.",
    ),
    (
        "ops_updates_request",
        "updates:apply",
        "Install one approved version on its registered target.",
    ),
    (
        "ops_updates_batchPlan",
        "updates:read",
        "Review eligible updates and the reason for every exclusion across selected hosts.",
    ),
    (
        "ops_updates_batchRequest",
        "updates:apply",
        "Queue the reviewed updates, in order per host, against the confirmed batch revision.",
    ),
    (
        "ops_updates_sourceCapture",
        "updates:read",
        "Read the last accepted measurement time and registered publisher for a host inventory source.",
    ),
    (
        "ops_updates_inventory",
        "updates:read",
        "Read current versions, inventory coverage and restart state by source.",
    ),
    (
        "ops_updates_list",
        "updates:read",
        "Browse packages, toolchains and image updates for one monitored source.",
    ),
    (
        "ops_updates_plan",
        "updates:read",
        "Inspect the verified candidate, change class and approval revision of an update.",
    ),
    (
        "ops_updates_policies",
        "updates:read",
        "Read the effective automatic installation policies and revisions.",
    ),
    (
        "ops_updates_policy",
        "updates:configure",
        "Confirm the automatic update policy for one installation target.",
    ),
    (
        "ops_updates_policyGroup",
        "updates:configure",
        "Atomically set a host or fleet's reviewed automatic update policies.",
    ),
    (
        "ops_updates_publish",
        "updates:publish",
        "Publish a software inventory under its registered machine identity.",
    ),
    (
        "ops_updates_configuration",
        "updates:read",
        "Read how each host's scripts, units and configuration differ from its installed release.",
    ),
    (
        "ops_updates_configurationRequest",
        "updates:apply",
        "Confirm one host configuration change: apply the release's files, install or restore a guarded file, restart a unit or remove a retired account.",
    ),
    (
        "ops_updates_check",
        "updates:refresh",
        "Queue a check for upstream and installed software versions.",
    ),
    (
        "ops_updates_prepare",
        "jobs:run",
        "Refresh software observations to prepare a selected update.",
    ),
    (
        "ops_infrastructure_availability",
        "infrastructure:read",
        "Read measured minute status and uptime for a saved resource over the last day, week, month and year.",
    ),
    (
        "ops_infrastructure_inventory",
        "infrastructure:read",
        "Read live resource inventory, including guests, storage, applications and devices.",
    ),
    (
        "ops_infrastructure_history",
        "infrastructure:read",
        "Read CPU, memory, network and disk measurements for a saved host and its devices.",
    ),
    (
        "ops_infrastructure_applicationHistory",
        "infrastructure:read",
        "Read bounded resource history for a monitored application.",
    ),
    (
        "ops_infrastructure_powerHistory",
        "infrastructure:read",
        "Read charge, runtime, load and voltage measurements for a saved UPS.",
    ),
    (
        "ops_releases_dependencies",
        "updates:read",
        "Read deployed source pins, the last upstream check and available versions.",
    ),
    (
        "ops_jobs_run",
        "jobs:run",
        "Queue a registered job with a caller-scoped request ID and its own operation permission.",
    ),
    (
        "ops_schedules_list",
        "schedules:read",
        "List registered schedules, policies and visible active runs.",
    ),
    (
        "ops_schedules_preview",
        "schedules:read",
        "Calculate the next three runs of a schedule in the server's time zone.",
    ),
    (
        "ops_schedules_update",
        "schedules:write",
        "Update the cadence of a registered schedule at its current version.",
    ),
    (
        "ops_schedules_setEnabled",
        "schedules:write",
        "Enable or disable a schedule at its selected version.",
    ),
    (
        "ops_alerts_list",
        "alerts:read",
        "Read current or resolved incidents, counts and freshness.",
    ),
    (
        "ops_alerts_occurrence",
        "alerts:read",
        "Read an incident by ID or from a visible notification.",
    ),
    (
        "ops_alerts_rules",
        "alerts:read",
        "Read the collected monitoring rules.",
    ),
    (
        "ops_backups_inventory",
        "backups:read",
        "Read current backup status and last successful completion for each target.",
    ),
    (
        "ops_backups_catalog",
        "backups:read",
        "Read datastore groups and their most recent backup.",
    ),
    (
        "ops_backups_snapshots",
        "backups:read",
        "Browse verified, failed and unverified snapshots in one backup group.",
    ),
    (
        "ops_infrastructure_summary",
        "infrastructure:read",
        "Read the latest saved infrastructure health summary.",
    ),
    (
        "ops_jobs_list",
        "jobs:read",
        "Browse the job queue and run history in selected sort order.",
    ),
    (
        "ops_jobs_activity",
        "jobs:read",
        "Read your active jobs, restart batches and recent completions.",
    ),
    (
        "ops_jobs_detail",
        "jobs:read",
        "Read a job's safe result and recorded events.",
    ),
    (
        "ops_jobs_cancel",
        "jobs:cancel",
        "Request cancellation of a queued or running job.",
    ),
    (
        "ops_notifications_list",
        "notifications:read",
        "Read the caller's inbox and filtered counts.",
    ),
    (
        "ops_notifications_publish",
        "notifications:publish",
        "Publish a notification under the calling machine's identity.",
    ),
    (
        "ops_notifications_acknowledge",
        "notifications:read",
        "Mark one notification read, unread or dismissed in your dashboard inbox.",
    ),
    (
        "ops_notifications_acknowledgeBatch",
        "notifications:read",
        "Mark existing notifications read or dismiss read notifications up to a fixed cursor.",
    ),
    (
        "ops_worker_overview",
        "worker:read",
        "Read worker capacity, queue age and current control state.",
    ),
    (
        "ops_worker_setPaused",
        "worker:control",
        "Pause or resume new worker claims at the given version.",
    ),
];

/// Existing queue and schedule controls use their scoped grants. Integration admissions
/// that require a fresh operator session are enforced at the common MCP boundary.
pub(crate) fn requires_fresh(op: &str, _input: &Value) -> bool {
    if matches!(
        op,
        "ops_releases_deployment_overview" | "ops_releases_overview"
    ) {
        return false;
    }
    if matches!(
        op,
        "ops_applications_inventory"
            | "ops_applications_logs"
            | "ops_logs_sources"
            | "ops_logs_query"
    ) {
        return false;
    }
    if maintenance::is_status(op) {
        return false;
    }
    if op.starts_with("ops_updates_") {
        return !matches!(
            op,
            "ops_updates_inventory"
                | "ops_updates_configuration"
                | "ops_updates_sourceCapture"
                | "ops_updates_batchPlan"
                | "ops_updates_list"
                | "ops_updates_plan"
                | "ops_updates_policies"
                | "ops_updates_publish"
                | "ops_updates_check"
                | "ops_updates_prepare"
        );
    }
    !matches!(
        op,
        "ops_jobs_run"
            | "ops_releases_dependencies"
            | "ops_jobs_list"
            | "ops_jobs_detail"
            | "ops_jobs_cancel"
            | "ops_jobs_activity"
            | "ops_schedules_list"
            | "ops_schedules_preview"
            | "ops_schedules_update"
            | "ops_schedules_setEnabled"
            | "ops_worker_overview"
            | "ops_worker_setPaused"
            | "ops_alerts_list"
            | "ops_alerts_occurrence"
            | "ops_alerts_rules"
            | "ops_backups_inventory"
            | "ops_backups_catalog"
            | "ops_backups_snapshots"
            | "ops_infrastructure_summary"
            | "ops_infrastructure_availability"
            | "ops_infrastructure_inventory"
            | "ops_infrastructure_history"
            | "ops_infrastructure_applicationHistory"
            | "ops_infrastructure_powerHistory"
            | "ops_notifications_list"
            | "ops_notifications_publish"
            | "ops_notifications_acknowledge"
            | "ops_notifications_acknowledgeBatch"
    )
}

pub(crate) fn restart_control(op: &str) -> bool {
    matches!(op, "ops_maintenance_request" | "ops_maintenance_restartAll")
}

pub(crate) fn human_control(op: &str) -> bool {
    releases::human_control(op)
        || restart_control(op)
        || op == "ops_updates_configurationRequest"
}

pub fn grant(op: &str) -> Option<&'static str> {
    TOOLS.iter().find(|row| row.0 == op).map(|row| row.1)
}

/// Report-only readers can inspect data without acknowledging inbox items, scheduling
/// a check or changing a preference that happens to use the same capability.
pub(crate) fn read_only(op: &str) -> bool {
    if matches!(
        op,
        "ops_releases_deployment_overview" | "ops_releases_overview"
    ) {
        return true;
    }
    if matches!(
        op,
        "ops_applications_inventory"
            | "ops_applications_logs"
            | "ops_logs_sources"
            | "ops_logs_query"
    ) {
        return true;
    }
    if maintenance::is_status(op) {
        return true;
    }
    if op.starts_with("ops_updates_") {
        return matches!(
            op,
            "ops_updates_inventory"
                | "ops_updates_configuration"
                | "ops_updates_sourceCapture"
                | "ops_updates_batchPlan"
                | "ops_updates_list"
                | "ops_updates_plan"
                | "ops_updates_policies"
        );
    }
    matches!(
        op,
        "ops_jobs_activity"
            | "ops_jobs_list"
            | "ops_jobs_detail"
            | "ops_schedules_list"
            | "ops_schedules_preview"
            | "ops_notifications_list"
            | "ops_worker_overview"
            | "ops_releases_dependencies"
            | "ops_alerts_list"
            | "ops_alerts_occurrence"
            | "ops_alerts_rules"
            | "ops_backups_inventory"
            | "ops_backups_catalog"
            | "ops_backups_snapshots"
            | "ops_infrastructure_summary"
            | "ops_infrastructure_inventory"
            | "ops_infrastructure_availability"
            | "ops_infrastructure_history"
            | "ops_infrastructure_applicationHistory"
            | "ops_infrastructure_powerHistory"
    )
}

fn object(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}

pub fn catalog() -> Vec<Tool> {
    TOOLS.iter().map(|(name, _, description)| {
        let mut schema = match *name {
            "ops_applications_inventory" => object(json!({}), &[]),
            "ops_releases_deployment_overview" | "ops_releases_overview" => object(json!({}),&[]),
            "ops_applications_logs" => applications::logs::schema(),
            "ops_logs_sources" | "ops_logs_query" => logs::schema(name),
            "ops_applications_request" => applications::control::schema(),
            op if releases::human_control(op)=>releases::schema(op),
            op if restart_control(op) => maintenance::admission::schema(op),
            op if maintenance::is_status(op) => maintenance::schema(op),
            op if op.starts_with("ops_updates_")=>updates::schema(op),
            "ops_worker_setPaused" => object(json!({"paused":{"type":"boolean"},"version":{"type":"integer","minimum":1}}), &["paused","version"]),
            "ops_worker_overview" => object(json!({}), &[]),
            op if op.starts_with("ops_jobs_") => jobs::schema(name),
            op if op.starts_with("ops_schedules_") => schedules::schema(name),
            "ops_alerts_list" | "ops_alerts_occurrence" => alerts::schema(name),
            "ops_infrastructure_history"|"ops_infrastructure_applicationHistory"|"ops_infrastructure_powerHistory"=>history::schema(name),
            "ops_infrastructure_availability"=>availability::schema(),
            op if !op.starts_with("ops_notifications_") => snapshots::schema(name),
            _ => inbox::schema(name),
        };
        if read_only(name) {schema["properties"]["resultPage"]=projection::schema();}
        Tool::new(*name, *description, schema.as_object().expect("operation schema").clone())
    }).collect()
}

pub async fn call(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let mut input = input;
    let page = projection::options(op, &mut input)?;
    let result = execute(pool, owner, op, input).await?;
    match page {
        Some(page) => page.select(result),
        None => Ok(result),
    }
}
async fn execute(
    pool: &PgPool,
    owner: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let actor = crate::actor(owner);
    match op {
        op if releases::human_control(op) => {
            releases::control(pool, &actor, op, input).await
        }
        "ops_applications_inventory" => applications::inventory(pool, input).await,
        "ops_releases_overview" => {
            releases::inventory::overview(pool, owner, input).await
        }
        "ops_releases_deployment_overview" => {
            releases::plans::overview(pool, input).await
        }
        "ops_applications_logs" => applications::logs::list(pool, input).await,
        "ops_logs_query" => logs::query(input).await,
        "ops_logs_sources" => {
            empty(&input)?;
            logs::sources().await
        }
        "ops_applications_request" => {
            applications::control::request(pool, &actor, input).await
        }
        op if restart_control(op) => {
            maintenance::admission::control(pool, &actor, op, input).await
        }
        op if maintenance::is_status(op) => {
            maintenance::read(pool, &actor, op, input).await
        }
        op if op.starts_with("ops_updates_") => {
            updates::call(pool, &actor, op, input).await
        }
        "ops_infrastructure_availability" => availability::read(pool, input).await,
        "ops_infrastructure_inventory" => {
            empty(&input)?;
            Ok(
                json!({"configured":snapshots::configured("HOMELAB_DASHBOARD_METRICS_URL"),"inventory":inventory::read(pool).await?}),
            )
        }
        "ops_infrastructure_history" | "ops_infrastructure_applicationHistory" => {
            history::read(pool, op, input).await
        }
        "ops_infrastructure_powerHistory" => history::power(pool, input).await,
        "ops_releases_dependencies" => {
            empty(&input)?;
            dependencies::overview(pool).await
        }
        "ops_jobs_run" => registry::run(pool, &actor, input).await,
        op if op.starts_with("ops_schedules_") => {
            schedules::call(pool, &actor, op, input).await
        }
        "ops_alerts_list" | "ops_alerts_occurrence" => {
            alerts::call(pool, &actor, op, input).await
        }
        "ops_alerts_rules" | "ops_infrastructure_summary" => {
            snapshots::call(pool, op, input).await
        }
        op if op.starts_with("ops_backups_") => snapshots::call(pool, op, input).await,
        op if op.starts_with("ops_jobs_") => jobs::call(pool, &actor, op, input).await,
        "ops_worker_overview" => {
            empty(&input)?;
            worker::overview(pool).await
        }
        "ops_worker_setPaused" => worker::set_paused(pool, &actor, input).await,
        _ if op.starts_with("ops_notifications_") => {
            inbox::call(pool, &actor, op, input).await
        }
        _ => Err(Error::missing("Unknown operations tool.")),
    }
}

fn empty(value: &Value) -> Result<(), Error> {
    match value.as_object() {
        Some(args) if args.is_empty() => Ok(()),
        _ => Err(Error::bad("This operation takes no arguments.")),
    }
}

async fn lock_queue(tx: &mut Transaction<'_, Postgres>) -> Result<(), Error> {
    sqlx::query("SELECT pg_advisory_xact_lock(1869440354, 1)")
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn audit(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    action: &str,
    target: &str,
) -> Result<(), Error> {
    sqlx::query(
        "INSERT INTO operation_audit(id,actor,action,target) VALUES ($1,$2,$3,$4)",
    )
    .bind(Uuid::now_v7())
    .bind(actor)
    .bind(action)
    .bind(target)
    .execute(&mut **tx)
    .await?;
    let event_kind = action
        .strip_prefix("jobs.schedule_")
        .map(|verb| format!("schedules.{verb}"));
    crate::events::append(
        tx,
        "system:operations",
        event_kind.as_deref().unwrap_or(action),
        target,
    )
    .await
}
