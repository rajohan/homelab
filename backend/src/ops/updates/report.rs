use super::{
    config::{Config, Source},
    regex,
};
use crate::{
    Error,
    ops::{lock_queue, registry},
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{Value, json};
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::collections::HashSet;
use uuid::Uuid;

pub(super) fn time(value: &Value) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value.as_str()?)
        .ok()
        .map(|d| d.to_utc())
}
pub(super) fn stale(report: &Value) -> bool {
    let now = Utc::now();
    let outdated = |timestamp: &Value, hours: i64| {
        time(timestamp).is_none_or(|t| {
            !(-60_000..=hours * 3_600_000).contains(&(now - t).num_milliseconds())
        })
    };
    report["complete"] != true
        || outdated(&report["capturedAt"], 26)
        || report["coveredKinds"]
            .as_array()
            .is_some_and(|l| l.iter().any(|k| k == "os"))
            && outdated(&report["repositoryMetadataAt"], 48)
}
pub(super) fn apt_fresh(report: &Value) -> bool {
    time(&report["aptObservedAt"]).is_some_and(|t| {
        (-60_000..=300_000).contains(&(Utc::now() - t).num_milliseconds())
    })
}
pub(super) async fn inventory(pool: &PgPool, sources: &[Source]) -> Result<Value, Error> {
    if sources.is_empty() {
        return Ok(json!([]));
    }
    let ids: Vec<_> = sources.iter().map(|s| s.id.clone()).collect();
    let rows=sqlx::query(r#"WITH sources AS(SELECT unnest($1::text[]) AS id)
        SELECT s.id,orig.captured_at<now()-interval '26 hours' AS stale,
            (r.value-'items'-'aptPlanner')||jsonb_build_object('total',jsonb_array_length(r.value->'items'),
                'available',counts.available,
                'security', counts.security, 'unknown', counts.unknown) AS report,
            rest.value||jsonb_build_object('stale',rest.captured_at NOT BETWEEN now()-interval '3 minutes' AND now()+interval '1 minute') AS restart
        FROM sources s LEFT JOIN operation_snapshots orig ON orig.key='updates:'||s.id
        LEFT JOIN operation_snapshots resolved ON resolved.key='updates.resolved:'||s.id AND resolved.value->>'capturedAt'=orig.value->>'capturedAt' AND resolved.captured_at BETWEEN now()-interval '26 hours' AND now()+interval '1 minute'
        CROSS JOIN LATERAL(SELECT coalesce(resolved.value,orig.value) AS value) r
        CROSS JOIN LATERAL (
            SELECT count(*) FILTER (WHERE i->>'status'='available') AS available,
                   count(*) FILTER (WHERE i->>'status'='available' AND i->>'security'='true') AS security,
                   count(*) FILTER (WHERE i->>'status'='unknown') AS unknown
            FROM jsonb_array_elements(r.value->'items') i
        ) counts
        LEFT JOIN operation_snapshots rest ON rest.key='updates.restart:'||s.id"#).bind(ids).fetch_all(pool).await?;
    let mut out = Vec::new();
    for s in sources {
        let row = rows
            .iter()
            .find(|r| r.get::<&str, _>("id") == s.id)
            .expect("source row retained by outer join");
        let report: Option<Value> = row.try_get("report")?;
        let report = report.unwrap_or(Value::Null);
        let restart: Option<Value> = row.try_get("restart")?;
        let outdated =
            row.try_get::<Option<bool>, _>("stale")?.unwrap_or(true) || stale(&report);
        out.push(json!({"id":s.id,"label":s.label,"report":report,"restart":restart,"stale":outdated}));
    }
    Ok(json!(out))
}
pub(super) async fn read<'c>(
    db: impl sqlx::Executor<'c, Database = Postgres>,
    source: &str,
) -> Result<Option<Value>, Error> {
    Ok(sqlx::query_scalar("SELECT coalesce(r.value,o.value)||jsonb_build_object('checkedAt',r.captured_at::text) FROM operation_snapshots o LEFT JOIN operation_snapshots r ON r.key='updates.resolved:'||$1 AND r.value->>'capturedAt'=o.value->>'capturedAt' AND r.captured_at BETWEEN now()-interval '26 hours' AND now()+interval '1 minute' WHERE o.key='updates:'||$1").bind(source).fetch_optional(db).await?)
}
const KINDS: [&str; 4] = ["os", "runtime", "application", "container"];
fn properties(v: &Value, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}
fn text(v: &mut Value, k: &str, max: usize) -> Result<(), Error> {
    let s = v[k]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.encode_utf16().count() <= max)
        .ok_or_else(invalid)?
        .to_owned();
    v[k] = s.into();
    Ok(())
}
fn invalid() -> Error {
    Error::bad("Invalid software update report.")
}
pub(super) fn checked_item(item: &mut Value, worker: bool) -> Result<(), Error> {
    if !properties(
        item,
        &[
            "id",
            "name",
            "kind",
            "installed",
            "available",
            "status",
            "security",
            "held",
            "release",
            "image",
            "pinned",
            "availableImage",
            "installedVersion",
            "availableVersion",
            "digestOnly",
            "candidateVerified",
            "availableChecksum",
            "imageTag",
            "platform",
            "offered",
            "rollout",
        ],
    ) {
        return Err(invalid());
    }
    for k in ["id", "name", "installed"] {
        text(item, k, 200)?;
    }
    if item.get("available").is_none() {
        return Err(invalid());
    }
    if !item["available"].is_null() {
        text(item, "available", 200)?;
    }
    if !item["kind"].as_str().is_some_and(|s| KINDS.contains(&s))
        || !matches!(
            item["status"].as_str(),
            Some("current" | "available" | "unknown")
        )
    {
        return Err(invalid());
    }
    for k in ["security", "held"] {
        if item.get(k).is_none() {
            item[k] = false.into();
        }
    }
    for k in [
        "held",
        "security",
        "pinned",
        "digestOnly",
        "candidateVerified",
    ] {
        if item.get(k).is_some_and(|v| !v.is_boolean()) {
            return Err(invalid());
        }
    }
    if item
        .get("release")
        .is_some_and(|v| !v.as_str().is_some_and(super::config::release))
    {
        return Err(invalid());
    }
    for (k, size) in [
        ("image", 300),
        ("availableImage", 300),
        ("installedVersion", 100),
        ("availableVersion", 100),
        ("rollout", 100),
    ] {
        if item.get(k).is_some() {
            text(item, k, size)?;
        }
    }
    // The release the vendor's update server offers this installation, or null for none.
    if item.get("offered").is_some_and(|v| {
        !v.is_null()
            && !v.as_str().is_some_and(|s| {
                s.len() <= 100 && regex!(r"^[0-9]+\.[0-9]+\.[0-9]+$").is_match(s)
            })
    }) || item.get("imageTag").is_some_and(|v| {
        !v.as_str()
            .is_some_and(|s| regex!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(s))
    }) || item.get("availableChecksum").is_some_and(|v| {
        !v.as_str()
            .is_some_and(|s| regex!(r"^[a-f0-9]{64}$").is_match(s))
    }) {
        return Err(invalid());
    }
    if let Some(p) = item.get_mut("platform") {
        if !properties(p, &["os", "architecture", "variant"]) {
            return Err(invalid());
        }
        for k in ["os", "architecture"] {
            text(p, k, 32)?;
        }
        if p.get("variant").is_some() {
            text(p, "variant", 32)?;
        }
    }
    if worker {
        return Ok(());
    }
    let map = item.as_object_mut().unwrap();
    for field in [
        "availableImage",
        "installedVersion",
        "availableVersion",
        "candidateVerified",
        "digestOnly",
        "rollout",
    ] {
        map.remove(field);
    }
    Ok(())
}
pub(super) fn checked_report(
    mut input: Value,
    now: DateTime<Utc>,
) -> Result<Value, Error> {
    if !properties(
        &input,
        &[
            "capturedAt",
            "rebootRequired",
            "rebootObservedAt",
            "repositoryMetadataAt",
            "aptObservedAt",
            "complete",
            "coveredKinds",
            "items",
        ],
    ) || !input["complete"].is_boolean()
        || input
            .get("rebootRequired")
            .is_some_and(|v| !v.is_null() && !v.is_boolean())
    {
        return Err(invalid());
    }
    let at = time(&input["capturedAt"]).ok_or_else(invalid)?;
    if !(-60_000..=3_600_000).contains(&(now - at).num_milliseconds()) {
        return Err(invalid());
    }
    if input.get("repositoryMetadataAt").is_none()
        || (!input["repositoryMetadataAt"].is_null()
            && time(&input["repositoryMetadataAt"])
                .is_none_or(|t| (t - at).num_milliseconds() > 60_000))
    {
        return Err(invalid());
    }
    if input.get("rebootObservedAt").is_some_and(|v| {
        time(v).is_none_or(|t| !(0..=60_000).contains(&(at - t).num_milliseconds()))
    }) {
        return Err(invalid());
    }
    if input
        .get("aptObservedAt")
        .is_some_and(|v| time(v).is_none())
    {
        return Err(invalid());
    }
    input.as_object_mut().unwrap().remove("aptObservedAt");
    let kinds = input["coveredKinds"]
        .as_array()
        .filter(|l| (1..=4).contains(&l.len()))
        .ok_or_else(invalid)?
        .clone();
    if kinds
        .iter()
        .any(|k| !k.as_str().is_some_and(|s| KINDS.contains(&s)))
    {
        return Err(invalid());
    }
    let mut ids = HashSet::new();
    let items = input["items"]
        .as_array_mut()
        .filter(|l| l.len() <= 5000)
        .ok_or_else(invalid)?;
    for i in items {
        checked_item(i, false)?;
        if !kinds.contains(&i["kind"]) || !ids.insert(i["id"].clone()) {
            return Err(invalid());
        }
    }
    Ok(input)
}
pub(in crate::ops) async fn restart(
    tx: &mut Transaction<'_, Postgres>,
    source: &str,
    required: Value,
    at: DateTime<Utc>,
) -> Result<(), Error> {
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('updates.restart:'||$1,$2,$3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at WHERE operation_snapshots.captured_at<excluded.captured_at")
        .bind(source).bind(json!({"required":required,"observedAt":at.to_rfc3339_opts(SecondsFormat::Millis,true)})).bind(at).execute(&mut **tx).await?;
    Ok(())
}
pub(super) async fn queue_check(
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
) -> Result<(), Error> {
    let enqueue=sqlx::query_scalar::<_,bool>(with_worker_catalog!("SELECT EXISTS(SELECT FROM catalogs WHERE value ? 'updates.releases') AND NOT EXISTS(SELECT 1 FROM job_schedules WHERE action='updates.releases' AND NOT enabled) AND NOT EXISTS(SELECT 1 FROM job_runs WHERE action='updates.releases' AND state='queued' AND NOT cancel_requested AND payload->>'source' IS NULL)")).fetch_one(&mut **tx).await?;
    if enqueue {
        let (def, raw) = registry::definition(tx, "updates.releases").await?;
        registry::enqueue(tx, &def, &raw, "system:updates", key, json!({})).await?;
    }
    Ok(())
}
pub(super) async fn publish(
    pool: &PgPool,
    conf: &Config,
    actor: &str,
    input: Value,
) -> Result<Value, Error> {
    let id = actor
        .strip_prefix("automation:")
        .and_then(|s| Uuid::parse_str(s).ok())
        .ok_or_else(|| {
            Error::forbidden("Update reports require a scoped automation account.")
        })?;
    let source = &conf
        .sources
        .iter()
        .find(|s| s.publisher == Some(id))
        .ok_or_else(|| {
            Error::forbidden("This account is not registered as an update source.")
        })?
        .id;
    let now = Utc::now();
    let report = checked_report(input, now)?;
    let at = time(&report["capturedAt"]).expect("validated timestamp");
    let mut tx = pool.begin().await?;
    lock_queue(&mut tx).await?;
    let accepted=sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('updates:'||$1,$2,$3) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at WHERE operation_snapshots.captured_at<excluded.captured_at")
        .bind(source).bind(&report).bind(at).execute(&mut *tx).await?.rows_affected()==1;
    if accepted {
        if let Some(required) = report.get("rebootRequired") {
            restart(
                &mut tx,
                source,
                required.clone(),
                time(&report["rebootObservedAt"]).unwrap_or(at).min(now),
            )
            .await?;
        }
        let key = format!(
            "updates-publication:{source}:{}",
            report["capturedAt"].as_str().unwrap()
        );
        queue_check(&mut tx, &key).await?;
        crate::events::append(&mut tx, "system:operations", "updates.observed", source)
            .await?;
    }
    tx.commit().await?;
    Ok(json!(crate::ops::responses::PublicationReceipt {
        accepted
    }))
}
pub(super) fn schema() -> Value {
    let text = |max| json!({"type":"string","minLength":1,"maxLength":max});
    let date = json!({"type":"string","format":"date-time"});
    let mut fields = json!({"id":text(200),"name":text(200),"installed":text(200),"available":{"anyOf":[text(200),{"type":"null"}]},"kind":{"enum":KINDS},"status":{"enum":["current","available","unknown"]}});
    for b in [
        "security",
        "held",
        "pinned",
        "candidateVerified",
        "digestOnly",
    ] {
        fields[b] = json!({"type":"boolean"});
    }
    for (k, n) in [
        ("release", 100),
        ("image", 300),
        ("availableImage", 300),
        ("installedVersion", 100),
        ("availableVersion", 100),
        ("imageTag", 128),
        ("rollout", 100),
    ] {
        fields[k] = text(n);
    }
    fields["availableChecksum"] = json!({"type":"string","pattern":"^[a-f0-9]{64}$"});
    fields["offered"] = json!({"anyOf":[{"type":"string","maxLength":100,"pattern":"^[0-9]+\\.[0-9]+\\.[0-9]+$"},{"type":"null"}]});
    fields["platform"] = crate::ops::object(
        json!({"os":text(32),"architecture":text(32),"variant":text(32)}),
        &["os", "architecture"],
    );
    crate::ops::object(
        json!({"capturedAt":date,"rebootRequired":{"type":["boolean","null"]},"rebootObservedAt":date,"repositoryMetadataAt":{"anyOf":[date,{"type":"null"}]},"aptObservedAt":date,"complete":{"type":"boolean"},"coveredKinds":{"type":"array","minItems":1,"maxItems":4,"items":{"enum":KINDS}},"items":{"type":"array","maxItems":5000,"items":crate::ops::object(fields,&["id","name","kind","installed","available","status"])}}),
        &[
            "capturedAt",
            "repositoryMetadataAt",
            "complete",
            "coveredKinds",
            "items",
        ],
    )
}
