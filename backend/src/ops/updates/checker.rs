use super::{
    config::{self, Config, Driver, Source, Target},
    feeds, oci, report,
};
use crate::{
    Error,
    ops::{
        self, Publication, host, publish_notification,
        registry::Definition,
        runtime::{Registry, claims::Claim},
    },
};
use chrono::{SecondsFormat, Utc};
use futures_util::{StreamExt, stream};
use homelab_versions::targets::ha;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    sync::{OnceCell, Semaphore},
    time::Instant,
};

pub(in crate::ops) fn register(entries: &mut Registry) -> Result<(), Error> {
    let config = config::load()?;
    if config.sources.is_empty() {
        return Ok(());
    }
    let owned = config
        .sources
        .iter()
        .filter(|s| s.publisher.is_none())
        .count();
    let apt = config
        .targets
        .iter()
        .filter(|t| matches!(t.driver, Driver::Apt))
        .count();
    let timeout = (120_000
        + config.sources.len() * 60_000
        + owned * ha::INVENTORY_TIMEOUT.as_millis() as usize
        + apt.div_ceil(8) * 15_000)
        .min(3_540_000);
    Definition{
        key:"updates.releases".into(),label:"Check available updates".into(),
        description:"Compare observed software versions and public image tags without installing updates.".into(),
        resource_class:"network".into(),capability:"updates:refresh".into(),resource_keys:vec!["snapshot:updates".into()],
        timeout_ms:timeout as i32,attempt_limit:2,retry_safe:true,interval_seconds:Some(3600),admission:None,
    }.register(entries)
}

fn now() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}
fn invalid() -> Error {
    Error::precondition("The update source returned an incomplete or invalid inventory.")
}
fn items_mut(value: &mut Value) -> Result<&mut Vec<Value>, Error> {
    value
        .get_mut("items")
        .and_then(Value::as_array_mut)
        .filter(|v| v.len() <= 5000)
        .ok_or_else(invalid)
}
fn unknown(item: &mut Value) {
    item["available"] = Value::Null;
    item["status"] = "unknown".into();
    item["candidateVerified"] = false.into();
    if let Some(map) = item.as_object_mut() {
        for field in [
            "availableImage",
            "availableVersion",
            "installedVersion",
            "digestOnly",
            "availableChecksum",
            "rollout",
        ] {
            map.remove(field);
        }
    }
}

// Hosts can overlap, but all of them share the same feed cache and request budget.
type Lookup = Arc<OnceCell<Option<Value>>>;
struct Lookups {
    entries: Mutex<HashMap<String, Lookup>>,
    requests: Semaphore,
}
impl Lookups {
    fn new() -> Self {
        Self {
            entries: Mutex::default(),
            requests: Semaphore::new(4),
        }
    }
}
async fn resolve(mut report: Value, lookups: &Lookups) -> Result<Value, Error> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let work = items_mut(&mut report)?.iter_mut().filter_map(|item| {
        // APT, firmware and Nextcloud apps use the candidate observed on this host.
        if matches!(
            item["release"].as_str(),
            Some("rpi-eeprom" | "nextcloud-app")
        ) {
            item["candidateVerified"] = (item["status"] == "available"
                && item["available"].as_str().is_some())
            .into();
            return None;
        }
        item["candidateVerified"] = false.into();
        if item["release"].is_null() && item["image"].is_null() {
            return None;
        }
        let key = if let Some(release) = item["release"].as_str() {
            let installed = matches!(release, "nextcloud" | "homelab-host")
                .then_some(&item["installed"]);
            serde_json::to_string(&("release", release, installed))
        } else {
            serde_json::to_string(&(
                "image",
                &item["image"],
                &item["installed"],
                &item["imageTag"],
                &item["platform"],
                &item["pinned"],
            ))
        }
        .expect("JSON lookup key");
        let cell = lookups
            .entries
            .lock()
            .expect("lookup cache")
            .entry(key)
            .or_default()
            .clone();
        Some((item, cell))
    });
    stream::iter(work)
        .for_each_concurrent(4, |(item, cell)| async move {
            unknown(item);
            let lookup = cell.get_or_init(|| async {
                let _permit = lookups
                    .requests
                    .acquire()
                    .await
                    .expect("open request budget");
                for _ in 0..2 {
                    let finish = (Instant::now() + Duration::from_secs(8)).min(deadline);
                    if Instant::now() >= finish {
                        break;
                    }
                    let check = async {
                        if let Some(release) = item["release"].as_str() {
                            let latest = feeds::latest(
                                release,
                                item["installed"].as_str().ok_or_else(invalid)?,
                            )
                            .await?;
                            Ok(json!({"available":latest,"candidateVerified":true}))
                        } else {
                            oci::update(item).await
                        }
                    };
                    if let Ok(Ok(data)) = tokio::time::timeout_at(finish, check).await {
                        return Some(data);
                    }
                }
                None
            });
            // A source timing out in the queue must not cache a miss for the others.
            let Ok(found) = tokio::time::timeout_at(deadline, lookup).await else {
                return;
            };
            if let Some(fields) = found.as_ref().and_then(Value::as_object) {
                item.as_object_mut().unwrap().extend(fields.clone());
                if item["release"].is_string() {
                    item["status"] = feeds::compare(
                        item["installed"].as_str().unwrap_or(""),
                        item["available"].as_str().unwrap_or(""),
                    )
                    .into();
                }
            }
            if item["release"] == "nextcloud" {
                feeds::rollout(item);
            }
        })
        .await;
    Ok(report)
}

async fn local_software(target: &Target, raw: &Value) -> Result<Value, Error> {
    let response = host::call(
        target,
        "software-inventory",
        &json!({"source":target.source}),
        Duration::from_secs(30),
    )
    .await?;
    if response.is_null() {
        return Ok(raw.clone());
    }
    let mut out = raw.clone();
    items_mut(&mut out)?.retain(|i| i["kind"] == "os");
    if response != json!({"empty":true}) {
        let mut fresh = report::checked_report(response, Utc::now())?;
        let kinds = out["coveredKinds"].as_array_mut().ok_or_else(invalid)?;
        kinds.retain(|k| k == "os");
        let extra = fresh["coveredKinds"].as_array().ok_or_else(invalid)?;
        if extra.iter().any(|k| k == "os") {
            return Err(invalid());
        }
        kinds.extend_from_slice(extra);
        items_mut(&mut out)?.append(items_mut(&mut fresh)?);
        out["complete"] = (raw["complete"] == true && fresh["complete"] == true).into();
    }
    Ok(out)
}

async fn live_apt(target: &Target, out: &mut Value) -> Result<(), Error> {
    let fresh = host::call(
        target,
        "apt-inventory",
        &Value::Null,
        Duration::from_secs(15),
    )
    .await?;
    merge_apt(out, fresh)
}

fn merge_apt(out: &mut Value, mut fresh: Value) -> Result<(), Error> {
    let planner = fresh["planner"].as_u64();
    let metadata = fresh
        .get_mut("repositoryMetadataAt")
        .ok_or_else(invalid)?
        .take();
    if !metadata.is_null() && report::time(&metadata).is_none() {
        return Err(invalid());
    }
    // Leave the previous rows intact if any part of this sample is invalid.
    let packages = items_mut(&mut fresh)?;
    let mut ids = HashSet::new();
    for package in &mut *packages {
        report::checked_item(package, false)?;
        if package["kind"] != "os" || !ids.insert(package["id"].clone()) {
            return Err(invalid());
        }
        package["candidateVerified"] = false.into();
    }
    let rows = items_mut(out)?;
    rows.retain(|i| i["kind"] != "os");
    rows.append(packages);
    out["aptObservedAt"] = now().into();
    out["aptPlanner"] = planner.into();
    out["repositoryMetadataAt"] = metadata;
    Ok(())
}

/// Read just the configured local component. This never refreshes the store
/// and the partial reply cannot be saved as a complete guest inventory.
pub(in crate::ops) async fn live_ha_item(target: &Target) -> Result<Value, Error> {
    let Driver::HomeAssistant {
        vmid, guest, item, ..
    } = &target.driver
    else {
        return Err(invalid());
    };
    if ha::Update::reported(item) != Some(ha::Update::Checksummed) {
        return Err(invalid());
    }
    let mut response = host::call(
        target,
        "ha-inventory",
        &json!({"vmid":vmid,"guest":guest,"item":item}),
        ha::ITEM_TIMEOUT,
    )
    .await?;
    let mut row = response.get_mut("item").ok_or_else(invalid)?.take();
    report::checked_item(&mut row, true)?;
    if row["id"] != *item || row["kind"] != "application" {
        return Err(invalid());
    }
    Ok(row)
}

async fn live_ha(target: &Target) -> Result<Value, Error> {
    let Driver::HomeAssistant { vmid, guest, .. } = &target.driver else {
        return Err(invalid());
    };
    let mut answer = host::call(
        target,
        "ha-inventory",
        &json!({"vmid":vmid,"guest":guest}),
        ha::INVENTORY_TIMEOUT,
    )
    .await?;
    let complete = answer["complete"].as_bool().ok_or_else(invalid)?;
    let rows = items_mut(&mut answer)?;
    if !(3..=ha::MAX_ADDONS + 7).contains(&rows.len()) {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    let mut addons = 0;
    for i in rows.iter_mut() {
        report::checked_item(i, true)?;
        let id = i["id"].as_str().ok_or_else(invalid)?;
        let update = ha::Update::reported(id).ok_or_else(invalid)?;
        let kind = if update == ha::Update::OperatingSystem {
            "os"
        } else {
            "application"
        };
        addons += usize::from(id.starts_with("ha:addon:"));
        if i["kind"] != kind || addons > ha::MAX_ADDONS || !ids.insert(id.to_owned()) {
            return Err(invalid());
        }
    }
    if !["ha:core", "ha:os", "ha:supervisor"]
        .iter()
        .all(|v| ids.contains(*v))
    {
        return Err(invalid());
    }
    let at = now();
    let mut report = json!({"capturedAt":at,"repositoryMetadataAt":at,"coveredKinds":["os","application"],"complete":complete});
    report["items"] = answer["items"].take();
    Ok(report)
}

struct Observation<'a> {
    source: &'a Source,
    original: Option<Value>,
    resolved: Value,
    apt: Option<&'a Target>,
}
#[derive(Default)]
struct Coverage {
    warnings: Vec<Value>,
    superseded: bool,
}
impl Coverage {
    fn warn(&mut self, source: &Source, reason: &str) {
        self.warnings
            .push(ops::jobs::version_warning(&source.label, reason));
    }

    fn record(&mut self, (source, current, resolved): (&Source, bool, Value)) {
        if !current {
            self.superseded = true;
            self.warn(
                source,
                "Inventory changed during the check. Check again for current versions.",
            );
        } else if report::stale(&resolved) {
            self.warn(source, "The inventory is incomplete or out of date.");
        } else if resolved["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|i| i["status"] == "unknown"))
        {
            self.warn(source, "Some versions could not be checked.");
        }
    }
}

impl<'a> Observation<'a> {
    async fn save(
        mut self,
        pool: &PgPool,
        claim: &Claim,
    ) -> Result<(&'a Source, bool, Value), Error> {
        let source = &self.source.id;
        let owned = self.source.publisher.is_none();
        let mut warning = None;
        if let Some(target) = self.apt {
            claim
                .progress(
                    pool,
                    &format!(
                        "Reading current installed packages and candidates for {}.",
                        self.source.label
                    ),
                )
                .await?;
            if live_apt(target, &mut self.resolved).await.is_err() {
                let fields = self.resolved.as_object_mut().unwrap();
                fields.remove("aptObservedAt");
                fields.remove("aptPlanner");
                self.resolved["complete"] = false.into();
                warning = Some((
                    "update check unavailable",
                    "Current package status could not be read. This source is excluded from updates; other sources can continue.",
                ));
            }
        } else if owned
            && self.resolved["complete"] == false
            && self
                .original
                .as_ref()
                .is_none_or(|v| v["complete"] != false)
        {
            warning = Some((
                "update check incomplete",
                "Supervisor could not confirm its health or all installed and available versions. Update installation is paused for this source.",
            ));
        }
        let mut tx = claim.queue_transaction(pool).await?;
        let current = if owned {
            let at = report::time(&self.resolved["capturedAt"]).ok_or_else(invalid)?;
            sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('updates:'||$1,$2,$3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at WHERE operation_snapshots.value=$4").bind(source).bind(&self.resolved).bind(at).bind(self.original.as_ref()).execute(&mut *tx).await?.rows_affected()==1
        } else {
            sqlx::query_scalar::<_,String>("SELECT key FROM operation_snapshots WHERE key='updates:'||$1 AND value=$2 FOR UPDATE").bind(source).bind(self.original.as_ref()).fetch_optional(&mut *tx).await?.is_some()
        };
        if current {
            sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('updates.resolved:'||$1,$2,now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at").bind(source).bind(&self.resolved).execute(&mut *tx).await?;
            crate::events::append(
                &mut tx,
                "system:operations",
                "updates.observed",
                source,
            )
            .await?;
            if let Some((title, message)) = warning {
                let notice = Publication {
                    key: format!("observation-failed:{}:{source}", claim.id),
                    title: format!("{}: {title}", self.source.label),
                    message: message.to_owned(),
                    severity: "error".to_owned(),
                    destination: Some("jobs".into()),
                };
                publish_notification(&mut tx, "updates", &notice, None).await?;
            }
        } else {
            let digest = ops::sha256(&serde_json::to_vec(&self.original)?);
            report::queue_check(
                &mut tx,
                &format!("updates-superseded:{}:{source}:{digest}", claim.id),
            )
            .await?;
        }
        tx.commit().await?;
        Ok((self.source, current, self.resolved))
    }
}
async fn observe<'a>(
    pool: &PgPool,
    source: &'a Source,
    config: &'a Config,
    lookups: &Lookups,
    claim: &Claim,
) -> Result<Option<Observation<'a>>, Error> {
    let owned = source.publisher.is_none();
    let raw=sqlx::query_scalar::<_,Value>("SELECT value FROM operation_snapshots WHERE key='updates:'||$1 AND ($2 OR captured_at>now()-interval '26 hours')").bind(&source.id).bind(owned).fetch_optional(pool).await?;
    let mut local = config.targets.iter().filter(|v| v.source == source.id);
    if owned {
        let target = local.next().ok_or_else(invalid)?;
        let value = match live_ha(target).await {
            Ok(v) => v,
            Err(_) => {
                let prior = raw.as_ref();
                let mut fallback = json!({
                    "capturedAt": prior.and_then(|v| v["capturedAt"].as_str()).map(str::to_owned).unwrap_or_else(now),
                    "repositoryMetadataAt": prior.map(|v| &v["repositoryMetadataAt"]),
                    "coveredKinds": ["os", "application"],
                    "items": [],
                    "complete": false,
                });
                if let Some(report) = prior {
                    fallback["items"] = report["items"].clone();
                    items_mut(&mut fallback)?.iter_mut().for_each(unknown);
                }
                fallback
            }
        };
        return Ok(Some(Observation {
            source,
            original: raw,
            resolved: value,
            apt: None,
        }));
    }
    let Some(raw) = raw else {
        return Ok(None);
    };
    let kinds = raw["coveredKinds"].as_array().ok_or_else(invalid)?;
    let apt = local.clone().find(|t| matches!(t.driver, Driver::Apt));
    let live = if let Some(target) = apt.or_else(|| local.next())
        && kinds.iter().any(|k| k != "os")
    {
        match local_software(target, &raw).await {
            Ok(v) => v,
            Err(_) => {
                claim
                    .progress(
                        pool,
                        &format!(
                            "Current software inventory for {} could not be read.",
                            source.label
                        ),
                    )
                    .await?;
                let mut v = raw.clone();
                v["complete"] = false.into();
                for i in v["items"]
                    .as_array_mut()
                    .ok_or_else(invalid)?
                    .iter_mut()
                    .filter(|i| i["kind"] != "os")
                {
                    *i = json!({"id":i["id"],"name":i["name"],"kind":i["kind"],"held":i["held"],"security":false,"installed":"Not reported","available":null,"status":"unknown","candidateVerified":false});
                }
                v
            }
        }
    } else {
        raw.clone()
    };
    let eligible = apt.filter(|_| kinds.iter().any(|k| k == "os"));
    Ok(Some(Observation {
        source,
        original: Some(raw),
        resolved: resolve(live, lookups).await?,
        apt: eligible,
    }))
}

/// Only revalidate a single candidate against an existing complete report.
/// Unknown candidates, old host tools and multi-item targets use the regular
/// source check. Never advance the source timestamp for a partial reading.
async fn confirm_target(
    pool: &PgPool,
    claim: &Claim,
    target: &Target,
) -> Result<bool, Error> {
    if target
        .home_assistant_update()
        .is_some_and(|kind| kind != ha::Update::Checksummed)
    {
        return Ok(false);
    }
    let source = &target.source;
    let Some(original) = sqlx::query_scalar::<_, Value>(
        "SELECT value FROM operation_snapshots WHERE key='updates:'||$1",
    )
    .bind(source)
    .fetch_optional(pool)
    .await?
    else {
        return Ok(false);
    };
    let Some(report) = report::read(pool, source).await? else {
        return Ok(false);
    };
    if report["checkedAt"].is_null()
        || report::stale(&report)
        || original["capturedAt"] != report["capturedAt"]
    {
        return Ok(false);
    }

    let mut packages = None;
    if matches!(target.driver, Driver::Apt) {
        // Package planning needs holds and dependencies together. Refresh only
        // that set, preserving both the publisher and release-check timestamps.
        let mut updated = report.clone();
        if live_apt(target, &mut updated).await.is_err() || report::stale(&updated) {
            return Ok(false);
        }
        updated
            .as_object_mut()
            .ok_or_else(invalid)?
            .remove("checkedAt");
        packages = Some(updated);
    } else if !candidate_matches(target, &report).await? {
        return Ok(false);
    }

    let mut tx = claim.queue_transaction(pool).await?;
    let unchanged = sqlx::query_scalar::<_,String>(
        "SELECT key FROM operation_snapshots WHERE key='updates:'||$1 AND value=$2 FOR UPDATE"
    ).bind(source).bind(&original).fetch_optional(&mut *tx).await?.is_some();
    if !unchanged || report::read(&mut *tx, source).await?.as_ref() != Some(&report) {
        let digest = ops::sha256(&serde_json::to_vec(&original)?);
        report::queue_check(
            &mut tx,
            &format!("updates-superseded:{}:{source}:{digest}", claim.id),
        )
        .await?;
        tx.commit().await?;
        return Err(Error::conflict(
            "Update inventory changed during preparation.",
        ));
    }
    if let Some(updated) = packages {
        sqlx::query(
            "UPDATE operation_snapshots SET value=$2 WHERE key='updates.resolved:'||$1",
        )
        .bind(source)
        .bind(updated)
        .execute(&mut *tx)
        .await?;
        crate::events::append(&mut tx, "system:operations", "updates.observed", source)
            .await?;
    }
    tx.commit().await?;
    claim.finish_report(
        &format!("Checked the update plan for {}.", target.label),
        Some(json!([])),
    )?;
    Ok(true)
}

async fn candidate_matches(target: &Target, report: &Value) -> Result<bool, Error> {
    let mut matches = report["items"]
        .as_array()
        .ok_or_else(invalid)?
        .iter()
        .filter(|i| super::selection::owns(target, i));
    let Some(previous) = matches.next() else {
        return Ok(false);
    };
    if matches.next().is_some()
        || super::selection::control(target, report, previous)["allowed"] != true
    {
        return Ok(false);
    }

    let fresh = match &target.driver {
        Driver::HomeAssistant { .. } => {
            let Ok(row) = live_ha_item(target).await else {
                // Older tools accept only full inventory requests.
                return Ok(false);
            };
            row
        }
        Driver::Docker { .. } | Driver::Native { .. } => {
            let Ok(mut local) = local_software(target, report).await else {
                return Ok(false);
            };
            if local["complete"] != true {
                return Ok(false);
            }
            let rows = items_mut(&mut local)?;
            rows.retain(|i| super::selection::owns(target, i));
            if rows.len() != 1 {
                return Ok(false);
            }
            let mut resolved = resolve(local, &Lookups::new()).await?;
            resolved["items"][0].take()
        }
        _ => return Ok(false),
    };
    Ok(&fresh == previous)
}

pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
    if let Some(id) = claim.payload["target"].as_str() {
        let conf = config::load()?;
        let target = conf
            .targets
            .iter()
            .find(|t| {
                t.id == id
                    && claim.payload["source"] == t.source
                    && claim.payload["purpose"] == "prepare"
            })
            .ok_or_else(|| Error::bad("Unknown update target."))?;
        claim
            .progress(
                pool,
                &format!("Checking the selected update for {}.", target.label),
            )
            .await?;
        if confirm_target(pool, claim, target).await? {
            return Ok(());
        }
    }
    refresh(
        pool,
        claim,
        claim.payload["source"].as_str(),
        claim.payload["purpose"] == "prepare",
    )
    .await
}

pub(super) async fn refresh(
    pool: &PgPool,
    claim: &Claim,
    requested: Option<&str>,
    prepare: bool,
) -> Result<(), Error> {
    let conf = config::load()?;
    if requested.is_some_and(|id| !conf.sources.iter().any(|s| s.id == id)) {
        return Err(Error::bad("Unknown update source."));
    }
    let rows=sqlx::query("SELECT key,extract(epoch FROM captured_at)::bigint AS observed FROM operation_snapshots WHERE key LIKE 'updates.resolved:%'").fetch_all(pool).await?;
    let mut oldest = HashMap::new();
    for r in rows {
        oldest.insert(
            r.try_get::<String, _>("key")?,
            r.try_get::<i64, _>("observed")?,
        );
    }
    let mut sources = conf
        .sources
        .iter()
        .filter(|s| requested.is_none_or(|id| id == s.id))
        .collect::<Vec<_>>();
    sources.sort_by_key(|s| {
        oldest
            .get(&format!("updates.resolved:{}", s.id))
            .copied()
            .unwrap_or(0)
    });
    let lookups = &Lookups::new();
    let mut coverage = Coverage::default();
    // Keep the five-minute APT observation window close to bulk/automatic
    // admission even when another host is slow.
    enum Check<'a> {
        Missing(&'a Source),
        Packages(Observation<'a>),
        Saved((&'a Source, bool, Value)),
    }
    let mut packages = Vec::new();
    let total = sources.len();
    let config = &conf;
    let mut pending = sources.into_iter().enumerate();
    let mut checks = stream::FuturesUnordered::new();
    loop {
        while checks.len() < 4 {
            let Some((index, source)) = pending.next() else {
                break;
            };
            // Progress and inventory writes lock the same claim. Keep polling
            // peers that may hold that lock while a new source waits for it.
            checks.push(async move {
                claim
                    .progress(
                        pool,
                        &format!(
                            "{} of {total} · Checking versions for {}.",
                            index + 1,
                            source.label
                        ),
                    )
                    .await?;
                let result = match observe(pool, source, config, lookups, claim).await? {
                    None => Check::Missing(source),
                    Some(o)
                        if o.apt.is_some()
                            && (prepare || claim.action == "updates.automatic") =>
                    {
                        Check::Packages(o)
                    }
                    Some(o) => Check::Saved(o.save(pool, claim).await?),
                };
                Ok::<_, Error>(result)
            });
        }
        let Some(result) = checks.next().await else {
            break;
        };
        match result? {
            Check::Saved(saved) => coverage.record(saved),
            Check::Packages(observation) => packages.push(observation),
            Check::Missing(_) if prepare && requested.is_some() => {
                return Err(Error::precondition(
                    "A current source inventory is required to prepare updates.",
                ));
            }
            Check::Missing(source) => {
                coverage.warn(source, "No current inventory was received.")
            }
        }
    }
    let mut pending = packages.into_iter();
    let mut saves = stream::FuturesUnordered::new();
    for item in pending.by_ref().take(8) {
        saves.push(item.save(pool, claim));
    }
    while let Some(result) = saves.next().await {
        coverage.record(result?);
        if let Some(item) = pending.next() {
            saves.push(item.save(pool, claim));
        }
    }
    if prepare && coverage.superseded {
        return Err(Error::conflict(
            "Update inventory changed during preparation.",
        ));
    }
    let complete = total - coverage.warnings.len();
    let message = match total {
        0 => "No update sources configured.".to_owned(),
        _ if complete < total => format!("Fully checked {complete} of {total} sources."),
        1 => "Checked all reported versions for one source.".to_owned(),
        _ => format!("Checked all reported versions for all {total} sources."),
    };
    if claim.action == "updates.releases" {
        claim.finish_report(&message, Some(Value::Array(coverage.warnings)))
    } else {
        claim.progress(pool, &message).await
    }
}
