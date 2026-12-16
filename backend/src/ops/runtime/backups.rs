use crate::{
    Error,
    ops::{
        http::{Endpoint, failed, hash_identity},
        metrics::{Samples, instant},
        responses::monitoring::{BackupGroup, SnapshotSummary, Verification},
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

#[path = "../../../host/src/backup/targets.rs"]
mod targets;

fn task_id(host: &str, task: &str) -> Result<String, Error> {
    Ok(serde_json::to_string(&[host, task])?)
}

fn stamp(seconds: f64) -> Option<String> {
    if !seconds.is_finite() || seconds <= 0.0 || seconds >= 8_640_000_000_000.0 {
        return None;
    }
    Some(
        DateTime::from_timestamp_millis((seconds * 1000.0) as i64)?
            .to_rfc3339_opts(SecondsFormat::Millis, true),
    )
}

pub(super) async fn status(
    source: &Endpoint,
    previous: Option<Value>,
) -> Result<Value, Error> {
    let vector = instant(
        source,
        r#"{__name__=~"homelab_backup_.+|homelab_host_health_last_run_timestamp_seconds|homelab_host_health_collector_success|up",job="node"}"#,
        true,
        None,
    )
    .await?;
    let now = Utc::now();
    let seconds = now.timestamp_millis() as f64 / 1000.0;
    let samples = Samples::live(vector, seconds);
    report(&samples, now, previous.as_ref())
}

fn report(
    samples: &Samples,
    now: DateTime<Utc>,
    previous: Option<&Value>,
) -> Result<Value, Error> {
    let seconds = now.timestamp_millis() as f64 / 1000.0;
    let available = |host: &str, task: &str| {
        let collector = match task {
            "pve-guest-job" => "pve-tasks",
            "pbs-config" => "backup-unit",
            name if name.starts_with("pbs-") => "pbs-tasks",
            _ => "backup-unit",
        };
        samples.host_health_fresh(host, seconds)
            && samples.host_collector(host, collector)
    };
    let mut subjects = BTreeSet::new();
    for labels in samples.labels("homelab_backup_history_known") {
        if let (Some(host), Some(task)) = (labels.get("host"), labels.get("task"))
            && !host.is_empty()
            && !task.is_empty()
        {
            subjects.insert((host.clone(), task.clone()));
        }
    }
    if let Some(previous) = previous {
        for row in previous["backups"].as_array().into_iter().flatten() {
            if let (Some(host), Some(task)) = (row["host"].as_str(), row["task"].as_str())
                && !available(host, task)
            {
                subjects.insert((host.into(), task.into()));
            }
        }
    }
    let mut backups = Vec::with_capacity(subjects.len());
    for (host, task) in subjects {
        let online = available(&host, &task);
        let measure = |suffix: &str| {
            if online {
                samples.measure(
                    &format!("homelab_backup_{suffix}"),
                    &[("host", &host), ("task", &task)],
                )
            } else {
                None
            }
        };
        let success = measure("last_success_timestamp_seconds");
        let max_age = measure("max_age_seconds");
        let known = measure("history_known") == Some(1.0);
        let last = measure("last_completed_success");
        let state = if measure("current_running") == Some(1.0) {
            "running"
        } else if measure("timer_enabled") == Some(0.0)
            || measure("timer_active") == Some(0.0)
        {
            "disabled"
        } else if measure("current_failed") == Some(1.0) || (known && last == Some(0.0)) {
            "failed"
        } else if let (Some(at), Some(age)) = (success, max_age)
            && known
            && last == Some(1.0)
            && at > 0.0
            && at <= seconds + 60.0
            && age > 0.0
        {
            if seconds - at > age {
                "overdue"
            } else {
                "healthy"
            }
        } else {
            "unknown"
        };
        let id = task_id(&host, &task)?;
        backups.push(json!({"id":id,"host":host,"task":task,"state":state,"lastSuccessAt":success.and_then(stamp),"lastFailureAt":measure("last_failure_timestamp_seconds").and_then(stamp),"maximumAgeSeconds":max_age}));
    }
    Ok(
        json!({"capturedAt":now.to_rfc3339_opts(SecondsFormat::Millis,true),"backups":backups}),
    )
}

#[derive(Deserialize, Ord, PartialOrd, Eq, PartialEq)]
#[serde(deny_unknown_fields)]
struct Store {
    datastore: String,
    #[serde(default)]
    namespace: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "kebab-case")]
struct Snapshot {
    backup_type: String,
    backup_id: String,
    backup_time: i64,
    size: Option<u64>,
    #[serde(default)]
    protected: bool,
    verification: Option<PbsVerification>,
}
#[derive(Deserialize)]
struct PbsVerification {
    state: String,
}
#[derive(Deserialize)]
struct Listing {
    data: Vec<Snapshot>,
}
fn segment(s: &str) -> bool {
    s.as_bytes()
        .first()
        .is_some_and(|c| c.is_ascii_alphanumeric() || *c == b'_')
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
}
// PBS worker IDs identify the root namespace. An identically named group
// in another namespace must never inherit that task's health.
fn monitored_task(store: &Store, name: &str) -> Result<Option<String>, Error> {
    if !store.namespace.is_empty() {
        return Ok(None);
    }
    let worker = format!("{}:{name}", store.datastore);
    targets::PBS_BACKUPS
        .iter()
        .find(|(key, _)| *key == worker)
        .map(|(_, task)| task_id("pbs", task))
        .transpose()
}

impl BackupGroup {
    fn record(
        &mut self,
        row: &Snapshot,
        at: &str,
        verification: Verification,
    ) -> Result<(), Error> {
        self.snapshot_count += 1;
        let summary = self.summary.as_mut().ok_or_else(failed)?;
        if at > self.latest_at.as_str() {
            self.latest_at = at.to_owned();
            self.latest_size_bytes = row.size;
            summary.latest_verification = verification;
        }
        summary.protected += u32::from(row.protected);
        match verification {
            Verification::Verified => {
                summary.verified += 1;
                if summary
                    .last_verified_at
                    .as_deref()
                    .is_none_or(|old| at > old)
                {
                    summary.last_verified_at = Some(at.to_owned());
                }
            }
            Verification::Failed => summary.failed += 1,
            Verification::Unverified => {}
        }
        Ok(())
    }
}

pub(super) async fn catalog(source: &Endpoint) -> Result<Value, Error> {
    let stores: Vec<Store> = serde_json::from_str(
        &std::env::var("HOMELAB_DASHBOARD_PBS_STORES").unwrap_or_else(|_| "[]".into()),
    )
    .map_err(|_| failed())?;
    if stores.is_empty()
        || stores.len() > 20
        || stores.iter().collect::<BTreeSet<_>>().len() != stores.len()
    {
        return Err(failed());
    }
    let now = Utc::now();
    let mut groups = BTreeMap::<(String, String, String), BackupGroup>::new();
    let mut snapshots = Vec::new();
    let mut seen = BTreeSet::new();
    for store in stores {
        if !segment(&store.datastore)
            || store.datastore.len() > 100
            || store.namespace.len() > 256
            || (!store.namespace.is_empty() && !store.namespace.split('/').all(segment))
        {
            return Err(failed());
        }
        let mut url = source.url(&format!(
            "/api2/json/admin/datastore/{}/snapshots",
            store.datastore
        ))?;
        if !store.namespace.is_empty() {
            url.query_pairs_mut().append_pair("ns", &store.namespace);
        }
        let rows: Listing = source.read(url).await?;
        if rows.data.len() + snapshots.len() > 5000 {
            return Err(failed());
        }
        for row in rows.data {
            if !matches!(row.backup_type.as_str(), "host" | "vm" | "ct")
                || !segment(&row.backup_id)
                || row.backup_id.len() > 100
                || !(1..=8_000_000_000).contains(&row.backup_time)
                || row.backup_time > now.timestamp() + 60
                || row.size.is_some_and(|s| s > 9_007_199_254_740_991)
            {
                return Err(failed());
            }
            let name = format!("{}/{}", row.backup_type, row.backup_id);
            let at = stamp(row.backup_time as f64).ok_or_else(failed)?;
            let verification = match row.verification.as_ref().map(|v| v.state.as_str()) {
                Some("ok") => Verification::Verified,
                Some("failed") => Verification::Failed,
                _ => Verification::Unverified,
            };
            let group = match groups.entry((
                store.datastore.clone(),
                store.namespace.clone(),
                name.clone(),
            )) {
                Entry::Occupied(entry) => entry.into_mut(),
                Entry::Vacant(entry) => entry.insert(BackupGroup {
                    id: hash_identity(&[
                        &source.raw,
                        &store.datastore,
                        &store.namespace,
                        &name,
                    ])?,
                    datastore: store.datastore.clone(),
                    namespace: store.namespace.clone(),
                    snapshot_count: 0,
                    latest_at: String::new(),
                    latest_size_bytes: None,
                    summary: Some(SnapshotSummary {
                        task_id: monitored_task(&store, &name)?,
                        verified: 0,
                        failed: 0,
                        protected: 0,
                        last_verified_at: None,
                        latest_verification: verification,
                    }),
                    name,
                }),
            };
            let id = format!("{}:{}", group.id, row.backup_time);
            if !seen.insert(id.clone()) {
                return Err(failed());
            }
            group.record(&row, &at, verification)?;
            snapshots.push(json!({"id":id,"groupId":group.id,"createdAt":at,"sizeBytes":row.size,"protected":row.protected,"verification":verification}));
        }
    }
    snapshots.sort_by(|a, b| b["createdAt"].as_str().cmp(&a["createdAt"].as_str()));
    Ok(
        json!({"capturedAt":Utc::now().to_rfc3339_opts(SecondsFormat::Millis,true),"groups":groups.into_values().collect::<Vec<_>>(),"snapshots":snapshots}),
    )
}
