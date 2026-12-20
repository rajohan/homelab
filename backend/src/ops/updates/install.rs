use super::{
    config::{Config, Driver, Target},
    report, selection,
};
use crate::{
    Error,
    ops::{lock_queue, registry, sha256},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sqlx::{PgConnection, PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub(super) const ENTRY_BUDGET: i32 = 1_530_000;
pub(super) const OVERHEAD: i32 = 60_000;
pub(super) const MAX_PER_HOST: usize =
    ((7 * 86_400_000 - OVERHEAD) / ENTRY_BUDGET) as usize;

fn digest(value: &impl Serialize) -> String {
    sha256(&serde_json::to_vec(value).expect("serializable update data"))
}
pub(super) fn batch_key(source: &str) -> String {
    format!("updates.batch.{}", &digest(&source)[..32])
}
fn bounded(s: &str, max: usize) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count() <= max
}

#[derive(Default)]
pub(super) struct Active {
    pub targets: HashSet<String>,
    pub resources: HashSet<String>,
    pub replacing: HashSet<String>,
}

/// Inspect both single and batch installations under the queue lock at admission.
/// An earlier request can recreate a container before a later job even starts.
pub(super) async fn active<'c>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    targets: &[Target],
) -> Result<Active, Error> {
    let rows = sqlx::query_as::<_, (Vec<String>, Vec<String>)>(
        r#"SELECT resource_keys,
            CASE WHEN starts_with(action, 'updates.install.')
                THEN ARRAY[split_part(action, '.', 3)]
                ELSE ARRAY(SELECT item->>'target' FROM jsonb_path_query(payload, '$.items[*]') item
                    WHERE item->>'target' IS NOT NULL)
            END
        FROM job_runs WHERE state IN ('queued','running')
            AND (starts_with(action,'updates.install.') OR starts_with(action,'updates.batch.'))"#,
    )
    .fetch_all(db)
    .await?;
    let mut active = Active::default();
    for (resources, items) in rows {
        active.targets.extend(items);
        active.resources.extend(resources);
    }
    for provider in targets.iter().filter(|t| active.targets.contains(&t.id)) {
        for consumer in targets.iter().filter(|t| selection::recreates(provider, t)) {
            active.replacing.insert(consumer.id.clone());
        }
    }
    Ok(active)
}

fn replacement_conflict() -> Error {
    Error::conflict(
        "Another update can recreate this container. Wait for it to finish, then refresh Software and confirm the current update.",
    )
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Request {
    install_latest: Option<bool>,
    target: String,
    item: String,
    revision: String,
    request_id: Uuid,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Install<'a> {
    #[serde(skip_serializing_if = "Option::is_none")]
    install_latest: Option<bool>,
    target: &'a str,
    item: &'a str,
    revision: &'a str,
    automatic: bool,
}

pub(super) async fn request(
    pool: &PgPool,
    config: &Config,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    if !crate::has_grant("jobs:run") {
        return Err(Error::forbidden("This account cannot submit update jobs."));
    }
    let p: Request = serde_json::from_value(input)?;
    if !super::is_hex_64(&p.revision)
        || !bounded(&p.item, 200)
        || !bounded(&p.target, 64)
        || p.install_latest == Some(false)
    {
        return Err(Error::bad("Invalid update confirmation."));
    }
    let target = config
        .targets
        .iter()
        .find(|t| t.id == p.target)
        .ok_or_else(|| {
            Error::precondition("This update target is not configured for installation.")
        })?;
    let label = if target.restarts_vm() {
        "A verified operator must confirm the Home Assistant VM restart."
    } else {
        "A verified operator must confirm Install latest."
    };
    if (p.install_latest == Some(true) || target.restarts_vm())
        && !actor.starts_with("human:")
    {
        return Err(Error::forbidden(label));
    }
    if target.latest() != p.install_latest.is_some() {
        return Err(Error::bad(
            "This update requires the matching installation confirmation.",
        ));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (def, raw) =
        registry::definition(&mut tx, &format!("updates.install.{}", target.id)).await?;
    let key = format!("{actor}:update:{}", p.request_id);
    let exists = sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS(SELECT 1 FROM job_runs WHERE idempotency_key=$1)",
    )
    .bind(&key)
    .fetch_one(&mut *tx)
    .await?;
    let r = report::read(&mut *tx, &target.source)
        .await?
        .unwrap_or(Value::Null);
    let item = r["items"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|i| i["id"] == p.item);
    if !exists {
        let i = item.ok_or_else(|| {
            Error::missing("The software observation is no longer available.")
        })?;
        if matches!(&target.driver, Driver::Apt) && !report::apt_fresh(&r) {
            return Err(Error::precondition(
                "Refresh the current package status and review the update before installing.",
            ));
        }
        let control = selection::control(target, &r, i);
        if let Some(reason) = control["reason"].as_str() {
            return Err(Error::precondition(reason));
        }
        if control["revision"] != p.revision {
            return Err(Error::conflict(
                "The update changed. Refresh and confirm the current version.",
            ));
        }
        if matches!(target.driver, Driver::Docker { .. })
            && active(&mut *tx, &config.targets)
                .await?
                .replacing
                .contains(&target.id)
        {
            return Err(replacement_conflict());
        }
    }
    let payload = Install {
        install_latest: p.install_latest,
        target: &p.target,
        item: &p.item,
        revision: &p.revision,
        automatic: false,
    };
    let label = format!(
        "Update {}",
        item.and_then(|i| i["name"].as_str())
            .unwrap_or(&target.label)
    );
    let id =
        registry::enqueue_integration(&mut tx, &def, &raw, actor, &key, &payload, &label)
            .await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scope {
    source: Option<String>,
}
#[derive(Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Entry {
    source: String,
    source_label: String,
    #[schemars(with = "crate::ops::responses::updates::UpdateItem")]
    item: Value,
    #[schemars(with = "Option<crate::ops::responses::updates::Control>")]
    control: Value,
    reason: Option<String>,
}
#[derive(Serialize, schemars::JsonSchema)]
pub(super) struct Plan {
    revision: String,
    entries: Vec<Entry>,
    eligible: usize,
    excluded: usize,
    hosts: usize,
}
fn pair(source: &str, id: &str) -> String {
    serde_json::to_string(&[source, id]).expect("string array")
}
fn limited(message: &str) -> Error {
    Error(axum::http::StatusCode::TOO_MANY_REQUESTS, message.into())
}

async fn plan(
    db: &mut PgConnection,
    conf: &Config,
    scope: Option<&str>,
) -> Result<Plan, Error> {
    if scope.is_some_and(|id| !conf.sources.iter().any(|s| s.id == id)) {
        return Err(Error::missing("This update source is not configured."));
    }
    let registered: HashSet<String> = sqlx::query_scalar(with_worker_catalog!(
        "SELECT DISTINCT jsonb_object_keys(value) FROM catalogs"
    ))
    .fetch_all(&mut *db)
    .await?
    .into_iter()
    .collect();
    let mut entries = Vec::new();
    let mut by_host = HashMap::new();
    for s in conf
        .sources
        .iter()
        .filter(|s| scope.is_none_or(|id| s.id == id))
    {
        let Some(r) = report::read(&mut *db, &s.id).await? else {
            continue;
        };
        let has_batch = registered.contains(&batch_key(&s.id));
        for i in r["items"]
            .as_array()
            .into_iter()
            .flatten()
            .filter(|i| i["status"] == "available")
        {
            if entries.len() >= 5000 {
                return Err(limited(
                    "There are too many updates for one confirmation. Select an individual host.",
                ));
            }
            let t = selection::owner(&conf.targets, &s.id, i);
            let control = t.map_or(Value::Null, |t| selection::control(t, &r, i));
            let registered_target = t.is_some_and(|t| {
                registered.contains(&format!("updates.install.{}", t.id))
            });
            let reason = if !has_batch {
                Some("No worker is configured for batch updates on this host.")
            } else if t.is_none() {
                Some("No single installer matches this package.")
            } else if !registered_target {
                Some("No worker is configured to install this package.")
            } else if t.is_some_and(|t|t.restarts_vm()) {
                Some("Home Assistant OS restarts the VM and requires separate confirmation.")
            } else if control["latestOnly"]==true {
                Some("Use Install latest to confirm this component individually.")
            } else if control["change"]=="major" {
                Some("Major upgrades require separate confirmation.")
            } else if i["kind"]=="runtime" {
                Some("Use the separate toolchain update controls.")
            } else {
                control["reason"].as_str()
            }.map(str::to_owned);
            if reason.is_none() {
                *by_host.entry(&s.id).or_insert(0usize) += 1;
            }
            entries.push(Entry {
                source: s.id.clone(),
                source_label: s.label.clone(),
                item: i.clone(),
                control,
                reason,
            });
        }
    }
    if by_host.values().any(|&n| n > MAX_PER_HOST) {
        return Err(limited(&format!(
            "A host can include at most {MAX_PER_HOST} updates in one batch. Install some updates individually before confirming this host."
        )));
    }
    entries.sort_by_cached_key(|e| {
        pair(&e.source, e.item["id"].as_str().unwrap_or(""))
            .encode_utf16()
            .collect::<Vec<_>>()
    });
    let eligible = by_host.values().sum();
    Ok(Plan {
        revision: digest(&(scope, &entries)),
        excluded: entries.len() - eligible,
        eligible,
        hosts: by_host.len(),
        entries,
    })
}
pub(super) async fn preview(
    pool: &PgPool,
    config: &Config,
    input: Value,
) -> Result<Value, Error> {
    let p: Scope = serde_json::from_value(input)?;
    let mut tx = pool.begin().await?;
    sqlx::query("SET TRANSACTION ISOLATION LEVEL REPEATABLE READ READ ONLY")
        .execute(&mut *tx)
        .await?;
    let result = plan(&mut tx, config, p.source.as_deref()).await?;
    tx.commit().await?;
    Ok(json!(result))
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Selected {
    source: String,
    item: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct BatchRequest {
    source: Option<String>,
    revision: String,
    request_id: Uuid,
    items: Option<Vec<Selected>>,
}
#[derive(Serialize)]
struct Approved<'a> {
    target: &'a str,
    item: &'a str,
    revision: &'a str,
}
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Batch<'a> {
    source: &'a str,
    scope: Option<&'a str>,
    revision: &'a str,
    request_id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    selection: Option<&'a str>,
    items: Vec<Approved<'a>>,
}

pub(super) async fn batch(
    pool: &PgPool,
    conf: &Config,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    if !crate::has_grant("jobs:run") {
        return Err(Error::forbidden("This account cannot submit update jobs."));
    }
    let p: BatchRequest = serde_json::from_value(input)?;
    if !super::is_hex_64(&p.revision)
        || p.source.as_ref().is_some_and(|s| !bounded(s, 100))
        || p.items.as_ref().is_some_and(|i| {
            !(1..=5000).contains(&i.len())
                || i.iter()
                    .any(|e| !bounded(&e.source, 100) || !bounded(&e.item, 200))
        })
    {
        return Err(Error::bad("Invalid update batch selection."));
    }
    let selection = p.items.as_ref().map(|rows| {
        let mut keys = rows
            .iter()
            .map(|e| pair(&e.source, &e.item))
            .collect::<Vec<_>>();
        keys.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        (digest(&keys), keys.into_iter().collect::<HashSet<_>>())
    });
    if p.items
        .as_ref()
        .zip(selection.as_ref())
        .is_some_and(|(rows, (_, set))| rows.len() != set.len())
    {
        return Err(Error::bad("An update can only be selected once."));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let prefix = format!("{actor}:update-batch:{}:", p.request_id);
    let records=sqlx::query_as::<_,(Uuid,Value)>("SELECT id,payload FROM job_runs WHERE starts_with(idempotency_key,$1) ORDER BY id").bind(&prefix).fetch_all(&mut *tx).await?;
    let selection_hash = selection.as_ref().map(|(h, _)| h.as_str());
    if !records.is_empty() {
        if records.iter().any(|(_, v)| {
            v["revision"] != p.revision
                || v["scope"].as_str() != p.source.as_deref()
                || v["selection"].as_str() != selection_hash
        }) {
            return Err(Error::conflict(
                "This request ID was already used for another update plan.",
            ));
        }
        tx.commit().await?;
        return Ok(json!(crate::ops::responses::BatchReceipt {
            id: records[0].0,
            ids: records.iter().map(|r| r.0).collect()
        }));
    }
    let checked = plan(&mut tx, conf, p.source.as_deref()).await?;
    if checked.revision != p.revision {
        return Err(Error::conflict(
            "The update plan changed. Close this dialog and review the current updates.",
        ));
    }
    let included = checked
        .entries
        .iter()
        .filter(|e| {
            e.reason.is_none()
                && selection.as_ref().is_none_or(|(_, keys)| {
                    keys.contains(&pair(&e.source, e.item["id"].as_str().unwrap_or("")))
                })
        })
        .collect::<Vec<_>>();
    if selection
        .as_ref()
        .is_some_and(|(_, set)| included.len() != set.len())
    {
        return Err(Error::conflict(
            "A selected update is not eligible in this plan.",
        ));
    }
    if included.is_empty() {
        return Err(Error::precondition(
            "No updates in this plan can be installed.",
        ));
    }
    if included.iter().any(|e| e.item["kind"] == "container") {
        let active = active(&mut *tx, &conf.targets).await?;
        if included.iter().any(|e| {
            e.control["target"]
                .as_str()
                .is_some_and(|id| active.replacing.contains(id))
        }) {
            return Err(replacement_conflict());
        }
    }
    let mut ids = Vec::new();
    for s in &conf.sources {
        let rows = included
            .iter()
            .copied()
            .filter(|e| e.source == s.id)
            .collect::<Vec<_>>();
        if rows.is_empty() {
            continue;
        }
        if rows.iter().any(|r| r.item["kind"] == "os")
            && !report::read(&mut *tx, &s.id)
                .await?
                .as_ref()
                .is_some_and(report::apt_fresh)
        {
            return Err(Error::precondition(
                "Refresh the current package status and review the update plan before installing.",
            ));
        }
        let items = rows
            .iter()
            .map(|e| Approved {
                target: e.control["target"].as_str().unwrap(),
                item: e.item["id"].as_str().unwrap(),
                revision: e.control["revision"].as_str().unwrap(),
            })
            .collect::<Vec<_>>();
        let payload = Batch {
            source: &s.id,
            scope: p.source.as_deref(),
            revision: &p.revision,
            request_id: p.request_id,
            selection: selection_hash,
            items,
        };
        ids.push(queue_batch(&mut tx, actor, &prefix, &payload, &s.label).await?);
    }
    tx.commit().await?;
    Ok(json!(crate::ops::responses::BatchReceipt {
        id: ids[0],
        ids
    }))
}
async fn queue_batch(
    tx: &mut Transaction<'_, Postgres>,
    actor: &str,
    prefix: &str,
    payload: &Batch<'_>,
    source_label: &str,
) -> Result<Uuid, Error> {
    let (mut def, raw) = registry::definition(tx, &batch_key(payload.source)).await?;
    let mut descriptor: indexmap::IndexMap<String, Value> = serde_json::from_str(&raw)?;
    def.timeout_ms = ENTRY_BUDGET * payload.items.len() as i32 + OVERHEAD;
    descriptor.insert("timeoutMs".into(), json!(def.timeout_ms));
    let count = payload.items.len();
    let unit = if count == 1 { "update" } else { "updates" };
    let label = format!("Update {source_label} · {count} {unit}");
    registry::enqueue_integration(
        tx,
        &def,
        &serde_json::to_string(&descriptor)?,
        actor,
        &format!("{prefix}{}", payload.source),
        payload,
        &label,
    )
    .await
}
