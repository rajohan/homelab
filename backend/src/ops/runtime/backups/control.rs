//! The operator confirms catalog metadata, never a command or host. Only a
//! currently connected, explicitly enabled worker offers this integration.
use super::{
    catalog,
    targets::{Control, Operation},
};
use crate::{
    Error,
    ops::{
        audit, host,
        http::{Endpoint, hash_identity},
        lock_queue, object,
        registry::{self, Definition},
        responses,
        runtime::{Completion, Registry, claims::Claim, collectors},
        updates::config::{self, Driver, Target},
    },
};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Transaction};
use std::time::Duration;
use uuid::Uuid;

const JOB: &str = "backups.control";
const UNAVAILABLE: &str = "Backup controls are not available on the current worker.";
const CHANGED: &str = "The selected backup changed or is no longer available. Refresh the catalog and review it again.";
const UNCONFIRMED: &str = "The backup operation could not be confirmed. Check the Proxmox task and snapshot before trying again.";
const BUSY: &str = "Another backup operation is in progress.";

#[derive(Clone, Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Selection {
    group_id: String,
    created_at: String,
    operation: Operation,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    request_id: Uuid,
    selection: Selection,
}

impl JsonSchema for Selection {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "BackupSelection".into()
    }
    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::Schema::try_from(selection_schema())
            .expect("fixed backup selection schema")
    }
}

pub(in crate::ops) fn selection_schema() -> Value {
    object(
        json!({
            "groupId":{"type":"string","pattern":"^[a-f0-9]{64}$"},
            "createdAt":{"type":"string","format":"date-time","description":"Creation time of the selected snapshot, or of the latest observed copy when creating a backup."},
            "operation":{"enum":["backup","backupProtected","verify","protect","unprotect"]}
        }),
        &["groupId", "createdAt", "operation"],
    )
}

pub(in crate::ops) fn schema() -> Value {
    let selection = selection_schema();
    object(
        json!({"requestId":{"type":"string","format":"uuid"},"selection":selection}),
        &["requestId", "selection"],
    )
}

fn endpoint() -> Option<Endpoint> {
    let endpoint = Endpoint::optional("PBS").ok()??;
    // Do not attach local control to a second server with a matching datastore name.
    if endpoint.raw.trim_end_matches('/') != "https://pbs.home.rajohan.no:8007" {
        return None;
    }
    let stores: Vec<super::Store> =
        serde_json::from_str(&std::env::var("HOMELAB_DASHBOARD_PBS_STORES").ok()?)
            .ok()?;
    stores
        .iter()
        .any(|s| s.datastore == "pve-backups" && s.namespace.is_empty())
        .then_some(endpoint)
}

fn enabled() -> bool {
    std::env::var("HOMELAB_DASHBOARD_PBS_CONTROLS").as_deref() == Ok("true")
}

pub(in crate::ops::runtime) fn register(entries: &mut Registry) -> Result<(), Error> {
    if !enabled() || endpoint().is_none() {
        return Ok(());
    }
    let config = config::load()?;
    if ["pbs", "pve", "sentinel", "nextcloud"]
        .iter()
        .any(|name| connection(&config.targets, name).is_none())
    {
        return Ok(());
    }
    Definition {
        key: JOB.into(),
        label: "Manage a PBS backup".into(),
        description: "One operator-confirmed backup, verification or protection change."
            .into(),
        resource_class: "host-heavy".into(),
        capability: "backups:manage".into(),
        resource_keys: vec![JOB.into()],
        timeout_ms: 7_500_000,
        attempt_limit: 1,
        retry_safe: false,
        interval_seconds: None,
        admission: Some("integration".into()),
    }
    .register(entries)
}

async fn availability(db: &mut sqlx::PgConnection) -> Result<(bool, bool), Error> {
    Ok(sqlx::query_as(with_worker_catalog!(
        "SELECT EXISTS(SELECT FROM live_catalogs WHERE value ? 'backups.control')
         AND NOT EXISTS(SELECT FROM worker_control WHERE id=1 AND paused),
         EXISTS(SELECT FROM job_runs WHERE action='backups.control' AND state IN('queued','running'))
         OR EXISTS(SELECT FROM release_deployments WHERE finished_at IS NULL)
         OR EXISTS(SELECT FROM operation_snapshots WHERE key='maintenance.proxmox.active')"
    )).fetch_one(db).await?)
}

fn permitted(source: &Endpoint, group: &Value) -> Option<String> {
    let name = group["name"].as_str()?;
    let id = hash_identity(&[&source.raw[..], "pve-backups", "", name]).ok()?;
    if group["datastore"] != "pve-backups"
        || group["namespace"] != ""
        || group["id"] != id
        || group["summary"].is_null()
    {
        return None;
    }
    Operation::Verify.host(name)?;
    Some(name.into())
}

pub(in crate::ops) async fn offer(
    pool: &PgPool,
    inventory: &mut Value,
) -> Result<(), Error> {
    if crate::is_external() {
        return Ok(());
    }
    let Some(source) = endpoint() else {
        return Ok(());
    };
    let Some(groups) = inventory["groups"].as_array_mut() else {
        return Ok(());
    };
    let (present, busy) = availability(&mut *pool.acquire().await?).await?;
    if present {
        for group in groups {
            if let Some(name) = permitted(&source, group) {
                group["controls"] = json!({
                    "backup":Operation::Backup.host(&name).is_some(),
                    "busy":busy
                });
            }
        }
    }
    Ok(())
}

impl Selection {
    // VM/container snapshots support creation with protection. The two
    // systemd services must finish first, then PBS protects the exact new copy.
    fn native_action(&self, name: &str) -> Operation {
        if self.operation == Operation::BackupProtected && name.starts_with("host/") {
            Operation::Backup
        } else {
            self.operation
        }
    }

    fn snapshot<'a>(&self, data: &'a Value) -> Option<&'a Value> {
        data["snapshots"]
            .as_array()?
            .iter()
            .find(|s| s["groupId"] == self.group_id && s["createdAt"] == self.created_at)
    }

    fn target(&self, source: &Endpoint, data: &Value) -> Option<Control> {
        let group = data["groups"]
            .as_array()?
            .iter()
            .find(|g| g["id"] == self.group_id)?;
        let name = permitted(source, group)?;
        let operation = self.native_action(&name);
        operation.host(&name)?;
        let row = self.snapshot(data)?;
        match self.operation {
            Operation::Backup | Operation::BackupProtected
                if group["latestAt"] != self.created_at =>
            {
                return None;
            }
            Operation::Protect if row["protected"] != false => return None,
            Operation::Unprotect if row["protected"] != true => return None,
            _ => {}
        }
        let time = self.created_at.parse::<DateTime<Utc>>().ok()?.timestamp();
        if !(1..=8_000_000_000).contains(&time)
            || row["id"] != format!("{}:{time}", self.group_id)
        {
            return None;
        }
        Some(Control {
            operation,
            group: name,
            time,
        })
    }

    fn created<'a>(&self, data: &'a Value) -> Option<&'a Value> {
        let mut added = data["snapshots"].as_array()?.iter().filter(|r| {
            r["groupId"] == self.group_id
                && r["createdAt"]
                    .as_str()
                    .is_some_and(|at| at > self.created_at.as_str())
        });
        let row = added.next()?;
        added.next().is_none().then_some(row)
    }

    fn protection_for(
        &self,
        source: &Endpoint,
        data: &Value,
        started: i64,
    ) -> Option<Control> {
        let row = self.created(data)?;
        let copy = Self {
            operation: Operation::Protect,
            group_id: self.group_id.clone(),
            created_at: row["createdAt"].as_str()?.into(),
        };
        let target = copy.target(source, data)?;
        // Refuse ambiguous results, including a pre-existing host snapshot
        // observed for the first time on refresh.
        (target.time >= started - 60 && target.group.starts_with("host/"))
            .then_some(target)
    }

    fn confirmed(&self, data: &Value) -> bool {
        if self.operation.creates() {
            return self.created(data).is_some_and(|row| {
                self.operation == Operation::Backup || row["protected"] == true
            });
        }
        let Some(snapshot) = self.snapshot(data) else {
            return false;
        };
        match self.operation {
            Operation::Verify => snapshot["verification"] == "verified",
            Operation::Protect => snapshot["protected"] == true,
            Operation::Unprotect => snapshot["protected"] == false,
            _ => false,
        }
    }
}

/// The worker's pinned connection to one host, as its package updates use it.
pub(in crate::ops) fn connection<'a>(
    targets: &'a [Target],
    name: &str,
) -> Option<&'a Target> {
    let id = format!("{name}-apt");
    targets.iter().find(|t| {
        t.id == id
            && t.source == name
            && matches!(t.driver, Driver::Apt)
            && t.sudo
            && t.user == "homelab-updater"
    })
}

struct Route {
    primary: Target,
    pbs: Target,
    keys: Vec<String>,
}

// Resolve both stages together. The second stage must use the same PBS
// endpoint that was leased before the first host call.
fn route(target: &Control) -> Result<Route, Error> {
    let missing = || Error::precondition(UNAVAILABLE);
    let targets = config::load()?.targets;
    let get = |name: &str| connection(&targets, name).ok_or_else(missing);
    let primary = get(target.operation.host(&target.group).ok_or_else(missing)?)?;
    let pbs = get("pbs")?;
    let mut keys = vec![JOB.to_owned()];
    keys.extend(pbs.resource_keys());
    keys.extend(primary.resource_keys());
    if target.operation.creates() {
        keys.extend(get("pve")?.resource_keys());
        // Nextcloud preparation affects PHP, timers and the database. PVE
        // recovery also transfers a copy to Sentinel.
        match target.group.as_str() {
            "vm/109" => keys.extend(get("nextcloud")?.resource_keys()),
            "host/pve" => keys.extend(get("sentinel")?.resource_keys()),
            _ => {}
        }
    }
    keys.sort_unstable();
    keys.dedup();
    Ok(Route {
        primary: primary.clone(),
        pbs: pbs.clone(),
        keys,
    })
}

fn label(selection: &Selection, name: &str) -> String {
    let verb = match selection.operation {
        Operation::Backup => return format!("Back up {name} to PBS"),
        Operation::BackupProtected => {
            return format!("Create protected backup of {name}");
        }
        Operation::Verify => "Verify",
        Operation::Protect => "Protect",
        Operation::Unprotect => "Remove protection from",
    };
    format!("{verb} {name} · {}", selection.created_at)
}

#[derive(Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct BackupPlan {
    pub selection: Selection,
    pub group: String,
    pub datastore: String,
    pub action: String,
    pub impact: String,
}

#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct BackupPreview {
    pub plan: BackupPlan,
    pub captured_at: String,
}

impl BackupPlan {
    pub(crate) fn at(&self) -> &str {
        &self.selection.created_at
    }
    pub(crate) fn removes_protection(&self) -> bool {
        self.selection.operation == Operation::Unprotect
    }
    pub(crate) fn creates(&self) -> bool {
        self.selection.operation.creates()
    }
}

fn describe(selection: Selection, target: &Control) -> BackupPlan {
    let (action, impact) = match selection.operation {
        Operation::Backup => (
            "Back up now",
            "Create one new snapshot. Scheduled backups and retention stay unchanged.",
        ),
        Operation::BackupProtected => (
            "Create protected backup",
            "Create one new snapshot and keep it through automatic cleanup until unprotected.",
        ),
        Operation::Verify => (
            "Verify snapshot",
            "PBS reads this copy to verify its contents. Other jobs may slow down. This is not a restore test.",
        ),
        Operation::Protect => (
            "Protect snapshot",
            "Automatic cleanup will keep this copy until its protection is removed.",
        ),
        Operation::Unprotect => (
            "Remove protection",
            "The next automatic cleanup can permanently delete this copy under the retention policy.",
        ),
    };
    let mut impact = impact.to_owned();
    if selection.operation.creates() && target.group == "vm/109" {
        impact.push_str(
            " Nextcloud enters maintenance mode while its database is prepared.",
        );
    }
    BackupPlan {
        selection,
        action: action.into(),
        impact,
        group: target.group.clone(),
        datastore: "pve-backups".into(),
    }
}

// Recompute this inside the queue transaction too. A preview is never a lease.
async fn resolve(
    db: &mut sqlx::PgConnection,
    selection: &Selection,
) -> Result<(Control, String), Error> {
    if !crate::ops::updates::is_hex_64(&selection.group_id)
        || selection.created_at.len() > 32
    {
        return Err(Error::bad("Invalid backup selection."));
    }
    let source = endpoint().ok_or_else(|| Error::precondition(UNAVAILABLE))?;
    let (present, busy) = availability(db).await?;
    if !present {
        return Err(Error::precondition(UNAVAILABLE));
    }
    if busy {
        return Err(Error::conflict(BUSY));
    }
    let data:Value=sqlx::query_scalar("SELECT value FROM operation_snapshots WHERE key='backups.catalog' AND captured_at > clock_timestamp()-interval '15 minutes'")
 .fetch_optional(&mut *db).await?.ok_or_else(||Error::conflict(CHANGED))?;
    let target = selection
        .target(&source, &data)
        .ok_or_else(|| Error::conflict(CHANGED))?;
    let captured = serde_json::from_value(data["capturedAt"].clone())?;
    Ok((target, captured))
}

pub(in crate::ops) async fn preview(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let selection = serde_json::from_value(input)?;
    let (target, captured_at) = resolve(&mut *pool.acquire().await?, &selection).await?;
    Ok(json!(BackupPreview {
        plan: describe(selection, &target),
        captured_at
    }))
}

pub(in crate::ops) async fn request(
    pool: &PgPool,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let Request {
        request_id,
        selection,
    } = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    let id = enqueue(&mut tx, actor, request_id, &selection, None).await?;
    tx.commit().await?;
    Ok(responses::id(id))
}

pub(crate) async fn approved(
    tx: &mut Transaction<'_, Postgres>,
    owner: &str,
    id: Uuid,
    plan: &BackupPlan,
) -> Result<Uuid, Error> {
    enqueue(tx, &crate::actor(owner), id, &plan.selection, Some(plan)).await
}

async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    request_id: Uuid,
    selection: &Selection,
    plan: Option<&BackupPlan>,
) -> Result<Uuid, Error> {
    if crate::is_external()
        || !crate::has_grant("jobs:run")
        || !crate::has_grant("backups:manage")
    {
        return Err(Error::forbidden(
            "Backup changes require a verified operator.",
        ));
    }
    let key = format!("{actor}:backup:{request_id}");
    lock_queue(tx).await?;
    if let Some((id, old)) = sqlx::query_as::<_, (Uuid, Value)>(
        "SELECT id,payload FROM job_runs WHERE idempotency_key=$1",
    )
    .bind(&key)
    .fetch_optional(&mut **tx)
    .await?
    {
        if plan.is_some() || old != json!(selection) {
            return Err(Error::conflict(
                "This request ID belongs to another backup selection.",
            ));
        }
        return Ok(id);
    }
    let (target, _) = resolve(tx, selection).await?;
    if plan.is_some_and(|prior| describe(selection.clone(), &target) != *prior) {
        return Err(Error::conflict(CHANGED));
    }
    let (mut definition, raw) = registry::definition(tx, JOB).await?;
    if definition.retry_safe
        || definition.attempt_limit != 1
        || definition.capability != "backups:manage"
    {
        return Err(Error::precondition(UNAVAILABLE));
    }
    definition.resource_keys = route(&target)?.keys;
    let id = registry::enqueue_integration(
        tx,
        &definition,
        &raw,
        actor,
        &key,
        selection,
        &label(selection, &target.group),
    )
    .await?;
    audit(tx, actor, "backups.requested", &id.to_string()).await?;
    Ok(id)
}

fn progress(operation: Operation) -> (&'static str, &'static str) {
    match operation {
        Operation::Backup => (
            "Creating a PBS backup.",
            "A new snapshot is present in PBS.",
        ),
        Operation::BackupProtected => (
            "Creating a protected PBS backup.",
            "PBS confirmed a new protected snapshot.",
        ),
        Operation::Verify => (
            "Verifying the selected snapshot in PBS.",
            "PBS verified the selected snapshot.",
        ),
        Operation::Protect => (
            "Protecting the selected snapshot.",
            "PBS confirmed snapshot protection.",
        ),
        Operation::Unprotect => (
            "Removing protection from the selected snapshot.",
            "PBS confirmed that protection was removed.",
        ),
    }
}

pub(in crate::ops) async fn run(
    pool: &PgPool,
    claim: &Claim,
) -> Result<Completion, Error> {
    let Some(source) = endpoint().filter(|_| enabled()) else {
        return Ok(Completion::Refused(UNAVAILABLE));
    };
    let selection: Selection = serde_json::from_value(claim.payload.clone())?;
    claim
        .progress(pool, "Checking the selected snapshot directly against PBS.")
        .await?;
    let before = catalog(&source).await?;
    let Some(target) = selection.target(&source, &before) else {
        collectors::store(pool, claim, "backups.catalog", before).await?;
        return Ok(Completion::Refused(CHANGED));
    };
    let route = route(&target)?;
    let mut tx = claim.transaction(pool).await?;
    // Never execute stale requests after a worker outage, or work submitted
    // through the generic jobs API. Resource leases must match this route.
    let valid: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT FROM job_runs WHERE id=$1 AND resource_keys=$2
            AND action='backups.control' AND starts_with(requested_by,'human:')
            AND attempt=1 AND attempt_limit=1 AND NOT retry_safe
            AND created_at>clock_timestamp()-interval '5 minutes')",
    )
    .bind(claim.id)
    .bind(&route.keys)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    if !valid {
        return Ok(Completion::Refused(
            "Backup confirmation expired or the route changed. Review the target again.",
        ));
    }
    let (message, done) = progress(selection.operation);
    claim.progress(pool, message).await?;
    let started = Utc::now().timestamp();
    let payload = json!(target);
    let result = claim
        .wait_for_host(
            pool,
            message,
            host::call(
                &route.primary,
                "backup-control",
                &payload,
                Duration::from_secs(7350),
            ),
        )
        .await;
    claim
        .progress(pool, "Checking the resulting snapshot in PBS.")
        .await?;
    let Ok(mut after) = catalog(&source).await else {
        return Ok(Completion::Refused(UNCONFIRMED));
    };
    let outcome = result.as_ref().ok().and_then(|v| v["result"].as_str());
    let mut confirmed = selection.confirmed(&after);
    if outcome == Some("completed")
        && !confirmed
        && selection.operation == Operation::BackupProtected
        && target.operation == Operation::Backup
    {
        let incomplete = Completion::Refused(
            "Host backup finished, but protection was not confirmed. Inspect the new copy in PBS.",
        );
        let protection = selection.protection_for(&source, &after, started);
        collectors::store(pool, claim, "backups.catalog", after).await?;
        let Some(protection) = protection else {
            return Ok(incomplete);
        };
        let message = "Protecting the new host snapshot in PBS.";
        claim.progress(pool, message).await?;
        let receipt = claim
            .wait_for_host(
                pool,
                message,
                host::call(
                    &route.pbs,
                    "backup-control",
                    &json!(protection),
                    Duration::from_secs(120),
                ),
            )
            .await;
        after = match catalog(&source).await {
            Ok(fresh) => fresh,
            Err(_) => return Ok(incomplete),
        };
        confirmed = receipt.is_ok_and(|v| v["result"] == "completed")
            && selection.confirmed(&after)
            && selection
                .created(&after)
                .and_then(|row| row["createdAt"].as_str())
                .is_some_and(|at| {
                    Some(at) == super::stamp(protection.time as f64).as_deref()
                });
        if !confirmed {
            collectors::store(pool, claim, "backups.catalog", after).await?;
            return Ok(incomplete);
        }
    }
    collectors::store(pool, claim, "backups.catalog", after).await?;
    Ok(match outcome {
        Some("completed") if confirmed => {
            claim.summary(done)?;
            Completion::Succeeded
        }
        Some("verificationFailed") => Completion::Refused(
            "PBS could not verify the selected snapshot. Check the PBS task log.",
        ),
        Some("busy") => Completion::Refused(BUSY),
        Some("changed") => Completion::Refused(CHANGED),
        _ => Completion::Refused(UNCONFIRMED),
    })
}
