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
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::OnceCell, time::Instant};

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
        + owned * 90_000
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
fn items(value: &Value) -> Result<&Vec<Value>, Error> {
    value["items"]
        .as_array()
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

type Lookups = HashMap<String, Arc<OnceCell<Option<Value>>>>;
async fn resolve(mut report: Value, lookups: &mut Lookups) -> Result<Value, Error> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let work = items(&report)?
        .iter()
        .cloned()
        .map(|item| {
            let key = if let Some(release) = item["release"].as_str() {
                json!([
                    "release",
                    release,
                    // These lookups depend on the installed version.
                    if matches!(release, "nextcloud" | "homelab-host") {
                        &item["installed"]
                    } else {
                        &Value::Null
                    }
                ])
            } else {
                json!([
                    "image",
                    item["image"],
                    item["installed"],
                    item["imageTag"],
                    item["platform"],
                    item["pinned"]
                ])
            };
            let cell = lookups.entry(key.to_string()).or_default().clone();
            (item, cell)
        })
        .collect::<Vec<_>>();
    let resolved = stream::iter(work)
        .map(|(mut item, cell)| async move {
            // The bootloader's candidate is an image its APT package ships on the host,
            // and Nextcloud's app store offers each app the release that suits this
            // installation, so the host's report stands the way its APT updates do.
            if matches!(
                item["release"].as_str(),
                Some("rpi-eeprom" | "nextcloud-app")
            ) {
                item["candidateVerified"] = (item["status"] == "available"
                    && item["available"].as_str().is_some())
                .into();
                return item;
            }
            item["candidateVerified"] = false.into();
            if item["release"].is_null() && item["image"].is_null() {
                return item;
            }
            unknown(&mut item);
            let found = cell
                .get_or_init(|| async {
                    for _ in 0..2 {
                        let finish =
                            (Instant::now() + Duration::from_secs(8)).min(deadline);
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
                                oci::update(&item).await
                            }
                        };
                        if let Ok(Ok(data)) = tokio::time::timeout_at(finish, check).await
                        {
                            return Some(data);
                        }
                    }
                    None
                })
                .await;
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
                feeds::rollout(&mut item);
            }
            item
        })
        .buffered(4)
        .collect::<Vec<_>>()
        .await;
    report["items"] = resolved.into();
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
    let mut rows: Vec<_> = items(raw)?
        .iter()
        .filter(|i| i["kind"] == "os")
        .cloned()
        .collect();
    if response != json!({"empty":true}) {
        let fresh = report::checked_report(response, Utc::now())?;
        let mut kinds: Vec<_> = raw["coveredKinds"]
            .as_array()
            .ok_or_else(invalid)?
            .iter()
            .filter(|v| *v == "os")
            .cloned()
            .collect();
        let extra = fresh["coveredKinds"].as_array().ok_or_else(invalid)?;
        if extra.iter().any(|k| k == "os") {
            return Err(invalid());
        }
        kinds.extend(extra.clone());
        rows.extend(items(&fresh)?.clone());
        out["coveredKinds"] = kinds.into();
        out["complete"] = (raw["complete"] == true && fresh["complete"] == true).into();
    }
    out["items"] = rows.into();
    Ok(out)
}

async fn live_apt(target: &Target, mut out: Value) -> Result<Value, Error> {
    let fresh = host::call(
        target,
        "apt-inventory",
        &Value::Null,
        Duration::from_secs(15),
    )
    .await?;
    let metadata = fresh.get("repositoryMetadataAt").ok_or_else(invalid)?;
    if !metadata.is_null() && report::time(metadata).is_none() {
        return Err(invalid());
    }
    let mut combined = items(&out)?
        .iter()
        .filter(|i| i["kind"] != "os")
        .cloned()
        .collect::<Vec<_>>();
    let mut ids = HashSet::new();
    for mut package in items(&fresh)?.clone() {
        report::checked_item(&mut package, false)?;
        if package["kind"] != "os" || !ids.insert(package["id"].clone()) {
            return Err(invalid());
        }
        package["candidateVerified"] = false.into();
        combined.push(package);
    }
    out["aptObservedAt"] = now().into();
    out["repositoryMetadataAt"] = metadata.clone();
    out["items"] = combined.into();
    Ok(out)
}

async fn live_ha(target: &Target) -> Result<Value, Error> {
    let Driver::HomeAssistant { vmid, guest, .. } = &target.driver else {
        return Err(invalid());
    };
    let answer = host::call(
        target,
        "ha-inventory",
        &json!({"vmid":vmid,"guest":guest}),
        Duration::from_secs(90),
    )
    .await?;
    let list = items(&answer)?;
    if !answer["complete"].is_boolean() || !(3..=518).contains(&list.len()) {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    let mut rows = list.clone();
    for i in &mut rows {
        report::checked_item(i, true)?;
        let id = i["id"].as_str().ok_or_else(invalid)?;
        let kind = if id == "ha:os" { "os" } else { "application" };
        if i["kind"]!=kind || !super::regex!(r"^ha:(core|os|supervisor|card:bubble-card|program:(?:certificate-receive|core-restart)|app:homelab-alloy|addon:[a-z0-9][a-z0-9_-]{0,99})$").is_match(id) || !ids.insert(id.to_owned()){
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
    Ok(
        json!({"capturedAt":at,"repositoryMetadataAt":at,"coveredKinds":["os","application"],"items":rows,"complete":answer["complete"]}),
    )
}

struct Observation<'a> {
    source: &'a Source,
    original: Option<Value>,
    resolved: Value,
    apt: Option<&'a Target>,
}
impl Observation<'_> {
    async fn save(mut self, pool: &PgPool, claim: &Claim) -> Result<bool, Error> {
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
            match live_apt(target, self.resolved.clone()).await {
                Ok(v) => self.resolved = v,
                Err(_) => {
                    self.resolved
                        .as_object_mut()
                        .unwrap()
                        .remove("aptObservedAt");
                    self.resolved["complete"] = false.into();
                    warning = Some((
                        "update check unavailable",
                        "Current package status could not be read. This source is excluded from updates; other sources can continue.",
                    ));
                }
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
        Ok(current)
    }
}
async fn observe<'a>(
    pool: &PgPool,
    source: &'a Source,
    config: &'a Config,
    lookups: &mut Lookups,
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
                let mut rows = prior.map(items).transpose()?.cloned().unwrap_or_default();
                rows.iter_mut().for_each(unknown);
                json!({"capturedAt":prior.and_then(|v|v["capturedAt"].as_str()).map(str::to_owned).unwrap_or_else(now),"repositoryMetadataAt":prior.map(|v|&v["repositoryMetadataAt"]),"coveredKinds":["os","application"],"items":rows,"complete":false})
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

pub(in crate::ops) async fn run(pool: &PgPool, claim: &Claim) -> Result<(), Error> {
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
    let mut lookups = Lookups::new();
    let mut apt = Vec::new();
    let mut stable = true;
    for source in sources {
        claim
            .progress(
                pool,
                &format!("Checking available versions for {}.", source.label),
            )
            .await?;
        if let Some(observation) =
            observe(pool, source, &conf, &mut lookups, claim).await?
        {
            if observation.apt.is_some() {
                apt.push(observation);
            } else {
                stable &= observation.save(pool, claim).await?;
            }
        } else if prepare && requested.is_some() {
            return Err(Error::precondition(
                "A current source inventory is required to prepare updates.",
            ));
        }
    }
    let mut pending = apt.into_iter();
    let mut checking = futures_util::stream::FuturesUnordered::new();
    for item in pending.by_ref().take(8) {
        checking.push(item.save(pool, claim));
    }
    while let Some(result) = checking.next().await {
        stable &= result?;
        if let Some(item) = pending.next() {
            checking.push(item.save(pool, claim));
        }
    }
    if prepare && !stable {
        return Err(Error::conflict(
            "Update inventory changed during preparation.",
        ));
    }
    Ok(())
}
