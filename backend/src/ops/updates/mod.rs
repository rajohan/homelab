pub(in crate::ops) mod automatic;
pub(in crate::ops) mod checker;
pub(in crate::ops) mod config;
pub(super) mod feeds;
mod install;
mod oci;
pub(super) mod policies;
pub(in crate::ops) mod report;
mod selection;
pub(in crate::ops) mod worker;

use crate::{
    Error,
    ops::{
        empty, lock_queue, object,
        page::{self, Cursor, Sort},
        registry,
    },
};
use config::{Config, Driver};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Check that the source still belongs to this publisher before using its measured capture.
async fn publisher_observation(
    pool: &PgPool,
    conf: &Config,
    source: &str,
) -> Result<Value, Error> {
    let publisher = conf
        .sources
        .iter()
        .find(|s| s.id == source)
        .and_then(|s| s.publisher)
        .ok_or_else(|| {
            Error::missing("This source has no registered inventory publisher.")
        })?;
    let captured: Option<chrono::DateTime<chrono::Utc>> = sqlx::query_scalar(
        "SELECT captured_at FROM operation_snapshots WHERE key='updates:'||$1",
    )
    .bind(source)
    .fetch_optional(pool)
    .await?;
    Ok(json!(crate::ops::responses::SourceCapture {
        publisher,
        captured_at: captured
    }))
}

pub(crate) fn host_installers(connection: &str) -> Result<Value, Error> {
    let targets = config::load()?.targets;
    let endpoint = targets
        .iter()
        .find(|t| t.id == connection)
        .ok_or_else(|| Error::missing("Unknown update connection."))?;
    let selected = targets
        .iter()
        .filter(|t| {
            t.same_endpoint(endpoint)
                && matches!(t.driver, Driver::Docker { .. } | Driver::Native { .. })
        })
        .map(|t| (t.revision(), &t.driver))
        .collect::<std::collections::BTreeMap<_, _>>();
    if selected.is_empty() {
        return Err(Error::missing("No software installers use this host."));
    }
    Ok(serde_json::to_value(selected)?)
}
macro_rules! regex {
    ($literal:literal) => {{
        static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
        RE.get_or_init(|| regex::Regex::new($literal).expect("static expression"))
    }};
}
pub(super) use regex;
const ORDER: &[&str] = &["name", "kind", "installed", "available", "status"];
pub(in crate::ops) use homelab_versions::APT_REVIEW;
pub(in crate::ops) const REVIEW: &str = "Manual approval required. The automatic installation was cancelled before making changes.";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct List {
    source: String,
    category: Option<String>,
    sort: Option<Sort>,
    cursor: Option<Cursor>,
    search: Option<String>,
    state: Option<String>,
    after: Option<String>,
    limit: Option<i32>,
}
async fn list(pool: &PgPool, conf: &Config, p: List) -> Result<Value, Error> {
    let source = p.source.trim();
    if !conf.sources.iter().any(|c| c.id == source) {
        return Err(Error::missing("This update source is not configured."));
    }
    let limit = page::limit(Some(p.limit.unwrap_or(50)))? as usize;
    let category = p.category.as_deref().unwrap_or("all");
    let status = p.state.as_deref().unwrap_or("attention");
    let search = p.search.as_deref().unwrap_or("");
    if !matches!(category, "all" | "toolchains" | "software")
        || !matches!(status, "attention" | "all")
        || search.encode_utf16().count() > 160
        || p.after
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.encode_utf16().count() > 200)
    {
        return Err(Error::bad("Invalid software inventory selection."));
    }
    let search = search.to_lowercase();
    let report = report::read(pool, source).await?.unwrap_or(Value::Null);
    let stale = report::stale(&report);
    let mut rows: Vec<&Value> = report["items"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|r| {
            (category == "all"
                || ((category == "toolchains") == (r["kind"] == "runtime")))
                && (status == "all" || r["status"] != "current" || stale)
                && r["name"]
                    .as_str()
                    .is_some_and(|n| n.to_lowercase().contains(&search))
                && (p.sort.is_some()
                    || p.after
                        .as_ref()
                        .is_none_or(|a| r["id"].as_str().is_some_and(|v| v > a.as_str())))
        })
        .collect();
    let count = rows.len();
    let mut cursor = Value::Null;
    if let Some(sort) = p.sort {
        if !ORDER.contains(&sort.id.as_str())
            || p.cursor.as_ref().is_some_and(|c| {
                c.sort != sort
                    || c.id.is_empty()
                    || c.id.encode_utf16().count() > 500
                    || c.value.is_object()
                    || c.value.is_array()
                    || c.value
                        .as_str()
                        .is_some_and(|s| s.encode_utf16().count() > 500)
            })
        {
            return Err(Error::bad("The sorting cursor does not match this table."));
        }
        fn cell<'a>(r: &'a Value, id: &str, stale: bool) -> &'a Value {
            if stale && id == "status" {
                &Value::Null
            } else {
                &r[id]
            }
        }
        let cmp = |r: &Value, v: &Value, id: &str| {
            page::compare_value(cell(r, &sort.id, stale), v, sort.direction)
                .then_with(|| r["id"].as_str().unwrap_or("").cmp(id))
        };
        if let Some(c) = p.cursor {
            rows.retain(|r| cmp(r, &c.value, &c.id).is_gt());
        }
        rows.sort_by(|a, b| {
            cmp(a, cell(b, &sort.id, stale), b["id"].as_str().unwrap_or(""))
        });
        if rows.len() > limit {
            let last = rows[limit - 1];
            cursor =
                json!({"sort":sort,"value":cell(last,&sort.id,stale),"id":last["id"]});
        }
    } else {
        rows.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    }
    rows.truncate(limit);
    let next = if count > limit {
        rows.last().map(|r| r["id"].clone())
    } else {
        None
    };
    let mut review = HashMap::new();
    let mut items = vec![];
    for r in rows {
        let mut selected = conf
            .targets
            .iter()
            .filter(|t| t.source == source && selection::owns(t, r));
        let first = selected.next();
        let t = first.filter(|_| selected.next().is_none());
        let mut item = r.clone();
        if r["status"] == "available"
            && let Some(target) = t.filter(|t| matches!(t.driver, Driver::Apt))
        {
            review.insert(
                r["id"].as_str().unwrap_or("").to_owned(),
                selection::automatic_keys(target, r).0,
            );
        }
        item["control"] = t
            .map(|t| selection::control(t, &report, r))
            .unwrap_or(Value::Null);
        items.push(item);
    }
    let keys: Vec<_> = review.values().cloned().collect();
    let failed: HashSet<String> = if keys.is_empty() {
        HashSet::new()
    } else {
        sqlx::query_scalar("SELECT idempotency_key FROM job_runs WHERE state='cancelled' AND message=$1 AND idempotency_key=ANY($2)").bind(REVIEW).bind(keys).fetch_all(pool).await?.into_iter().collect()
    };
    for r in &mut items {
        r["manualReview"] = json!(
            r["id"]
                .as_str()
                .and_then(|id| review.get(id))
                .is_some_and(|k| failed.contains(k))
        );
    }
    Ok(json!({"items":items,"nextCursor":next,"nextSortCursor":cursor,"stale":stale}))
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Prepare {
    target: Option<String>,
    source: Option<String>,
    request_id: Uuid,
}
async fn check(
    pool: &PgPool,
    conf: &Config,
    actor: &str,
    prepare: bool,
    input: Value,
) -> Result<Value, Error> {
    if !input.is_object()
        || (!prepare && input.as_object().unwrap().keys().any(|k| k != "requestId"))
    {
        return Err(Error::bad("Invalid update check."));
    }
    let p: Prepare = serde_json::from_value(input)?;
    if !crate::has_grant("jobs:run")
        || !(crate::has_grant("updates:refresh")
            || prepare && crate::has_grant("updates:apply"))
    {
        return Err(Error::forbidden("This account cannot check updates."));
    }
    if conf.sources.is_empty() {
        return Err(Error::precondition("No update sources are configured."));
    }
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let (definition, raw) = registry::definition(&mut tx, "updates.releases").await?;
    let (key, input) = if prepare {
        let target = p
            .target
            .as_ref()
            .map(|s| {
                conf.targets.iter().find(|t| t.id == *s).ok_or_else(|| {
                    Error::missing("This update target is not configured.")
                })
            })
            .transpose()?;
        let source = target.map(|t| &t.source).or(p.source.as_ref());
        if p.source
            .as_ref()
            .zip(target)
            .is_some_and(|(s, t)| s != &t.source)
            || source.is_some_and(|s| !conf.sources.iter().any(|c| c.id == *s))
        {
            return Err(Error::missing("This update source is not configured."));
        }
        let mut args = json!({"purpose":"prepare"});
        if let Some(s) = source {
            args["source"] = json!(s);
        }
        (format!("{actor}:prepare-update:{}", p.request_id), args)
    } else {
        let key = format!("{actor}:check-updates:{}", p.request_id);
        if let Some(id)=sqlx::query_scalar::<_,Uuid>("SELECT id FROM job_runs WHERE action='updates.releases' AND (idempotency_key=$1 OR(state IN('queued','running') AND NOT cancel_requested AND payload->>'source' IS NULL AND payload->>'purpose' IS NULL)) ORDER BY(idempotency_key=$1) DESC,created_at DESC LIMIT 1").bind(&key).fetch_optional(&mut *tx).await?{
            tx.commit().await?;return Ok(crate::ops::responses::id(id));
        }
        let keys = conf
            .sources
            .iter()
            .map(|s| format!("updates:{}", s.id))
            .collect::<Vec<_>>();
        if conf.sources.iter().all(|s|s.publisher.is_some())&&!sqlx::query_scalar::<_,bool>("SELECT EXISTS(SELECT 1 FROM operation_snapshots WHERE key=ANY($1) AND captured_at>now()-interval '26 hours')").bind(keys).fetch_one(&mut *tx).await?{return Err(Error::precondition("No source has published inventory in the last 26 hours. Refresh a host publisher before checking versions."));}
        (key, json!({}))
    };
    let id = registry::enqueue(&mut tx, &definition, &raw, actor, &key, input).await?;
    tx.commit().await?;
    Ok(crate::ops::responses::id(id))
}
pub(super) fn schema(op: &str) -> Value {
    let text = |n| json!({"type":"string","minLength":1,"maxLength":n});
    let request = json!({"type":"string","format":"uuid"});
    match op {
        "ops_updates_request" => object(
            json!({"installLatest":{"const":true},"target":text(64),"item":text(200),"revision":{"type":"string","pattern":"^[a-f0-9]{64}$"},"requestId":request}),
            &["target", "item", "revision", "requestId"],
        ),
        "ops_updates_batchPlan" => object(json!({"source":text(100)}), &[]),
        "ops_updates_batchRequest" => object(
            json!({"source":text(100),"revision":{"type":"string","pattern":"^[a-f0-9]{64}$"},"requestId":request,"items":{"type":"array","minItems":1,"maxItems":5000,"items":object(json!({"source":text(100),"item":text(200)}),&["source","item"])}}),
            &["revision", "requestId"],
        ),
        "ops_updates_inventory" | "ops_updates_policies" => object(json!({}), &[]),
        "ops_updates_check" => object(json!({"requestId":request}), &["requestId"]),
        "ops_updates_prepare" => object(
            json!({"requestId":request,"source":text(100),"target":text(64)}),
            &["requestId"],
        ),
        "ops_updates_plan" => object(
            json!({"target":text(64),"item":text(200)}),
            &["target", "item"],
        ),
        "ops_updates_list" => {
            let mut args = page::params(ORDER);
            for (k, v) in [
                ("source", text(100)),
                ("after", text(200)),
                ("search", json!({"type":"string","maxLength":160})),
                (
                    "state",
                    json!({"enum":["all","attention"],"default":"attention"}),
                ),
                (
                    "category",
                    json!({"enum":["all","software","toolchains"],"default":"all"}),
                ),
            ] {
                args[k] = v;
            }
            args["limit"]["default"] = 50.into();
            object(args, &["source"])
        }
        "ops_updates_sourceCapture" => object(
            json!({"source":{"type":"string","maxLength":64}}),
            &["source"],
        ),
        "ops_updates_publish" => report::schema(),
        _ => policies::schema(op),
    }
}
pub(super) async fn call(
    pool: &PgPool,
    actor: &str,
    op: &str,
    input: Value,
) -> Result<Value, Error> {
    let conf = config::load()?;
    match op {
        "ops_updates_request" => install::request(pool, &conf, actor, input).await,
        "ops_updates_batchPlan" => install::preview(pool, &conf, input).await,
        "ops_updates_batchRequest" => install::batch(pool, &conf, actor, input).await,
        "ops_updates_sourceCapture" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Source {
                source: String,
            }
            let source: Source = serde_json::from_value(input)?;
            publisher_observation(pool, &conf, &source.source).await
        }
        "ops_updates_inventory" => {
            empty(&input)?;
            report::inventory(pool, &conf.sources).await
        }
        "ops_updates_policies" => {
            empty(&input)?;
            Ok(json!(policies::read(pool, &conf.targets).await?))
        }
        "ops_updates_policy" | "ops_updates_policyGroup" => {
            policies::write(pool, &conf, actor, op, input).await
        }
        "ops_updates_list" => list(pool, &conf, serde_json::from_value(input)?).await,
        "ops_updates_check" | "ops_updates_prepare" => {
            check(pool, &conf, actor, op == "ops_updates_prepare", input).await
        }
        "ops_updates_publish" => report::publish(pool, &conf, actor, input).await,
        "ops_updates_plan" => {
            #[derive(Deserialize)]
            #[serde(deny_unknown_fields)]
            struct Request {
                target: String,
                item: String,
            }
            let p: Request = serde_json::from_value(input)?;
            let t = conf
                .targets
                .iter()
                .find(|t| t.id == p.target)
                .ok_or_else(|| Error::missing("This update target is not configured."))?;
            let r = report::read(pool, &t.source).await?.unwrap_or(Value::Null);
            let i = r["items"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|i| i["id"] == p.item)
                .ok_or_else(|| {
                    Error::missing("This software observation is no longer available.")
                })?;
            Ok(json!({"item":i,"control":selection::control(t,&r,i)}))
        }
        _ => Err(Error::missing("Unknown update operation.")),
    }
}

pub(super) fn batch_plan_schema() -> Value {
    crate::mcp::serialized_schema::<install::Plan>()
}
