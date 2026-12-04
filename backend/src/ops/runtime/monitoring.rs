use super::Claim;
use crate::{
    Error,
    ops::{
        Publication,
        http::{Endpoint, failed, hash_identity},
        publish_notification,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Deserialize)]
struct Rules {
    status: String,
    data: Groups,
}
#[derive(Deserialize)]
struct Groups {
    groups: Vec<Group>,
}
#[derive(Deserialize)]
struct Group {
    name: String,
    #[serde(default)]
    file: String,
    interval: f64,
    rules: Vec<Rule>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Rule {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    state: Option<String>,
    health: Option<String>,
    last_evaluation: Option<String>,
    #[serde(default)]
    duration: f64,
}
fn bounded(s: &str, max: usize) -> bool {
    s.encode_utf16().count() <= max
}

pub(super) async fn rules(source: &Endpoint) -> Result<Value, Error> {
    let response: Rules = source.read(source.url("/api/v1/rules")?).await?;
    let now = Utc::now();
    if response.status != "success" || response.data.groups.len() > 200 {
        return Err(failed());
    }
    let mut rows = Vec::new();
    let mut ids = HashSet::new();
    for g in response.data.groups {
        if !bounded(&g.name, 200)
            || !bounded(&g.file, 4096)
            || g.interval < 1.0
            || g.rules.len() > 2000
        {
            return Err(failed());
        }
        for (position, r) in g.rules.iter().enumerate() {
            if !bounded(&r.name, 200)
                || !matches!(r.kind.as_str(), "alerting" | "recording")
                || r.duration < 0.0
            {
                return Err(failed());
            }
            if r.kind != "alerting" {
                continue;
            }
            let at = r
                .last_evaluation
                .as_ref()
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.to_utc())
                .filter(|t| {
                    t.timestamp_millis() > 0
                        && t.timestamp_millis() <= now.timestamp_millis() + 60_000
                });
            let recent = at.is_some_and(|t| {
                ((now.timestamp_millis() - t.timestamp_millis()) as f64)
                    < (180.0_f64.max(3.0 * g.interval) * 1000.0)
            });
            let health = match (recent, r.health.as_deref()) {
                (true, Some("ok")) => "healthy",
                (true, Some("err" | "error")) => "error",
                _ => "unknown",
            };
            let state = if recent {
                r.state
                    .as_deref()
                    .filter(|s| matches!(*s, "inactive" | "pending" | "firing"))
                    .unwrap_or("unknown")
            } else {
                "unknown"
            };
            let id = hash_identity(&(&source.raw, &g.file, &g.name, &r.name, position))?;
            if !ids.insert(id.clone()) || ids.len() > 2000 {
                return Err(failed());
            }
            rows.push(json!({"id":id,"name":r.name,"group":g.name,"state":state,"health":health,"lastEvaluationAt":at.map(|t|t.to_rfc3339_opts(SecondsFormat::Millis,true)),"intervalSeconds":g.interval,"durationSeconds":r.duration}));
        }
    }
    rows.sort_by(|a, b| {
        (a["group"].as_str(), a["name"].as_str())
            .cmp(&(b["group"].as_str(), b["name"].as_str()))
    });
    Ok(json!({"capturedAt":now.to_rfc3339_opts(SecondsFormat::Millis,true),"rules":rows}))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Alert {
    fingerprint: String,
    labels: Labels,
    starts_at: String,
    ends_at: DateTime<Utc>,
    status: Status,
}
#[derive(Deserialize)]
struct Status {
    state: String,
}
#[derive(Deserialize)]
struct Labels {
    alertname: String,
    host: Option<String>,
    service: Option<String>,
    component: Option<String>,
    severity: Option<String>,
}
struct Incident {
    key: String,
    name: String,
    host: Option<String>,
    service: Option<String>,
    state: &'static str,
    severity: &'static str,
    started: DateTime<Utc>,
}

async fn read_alerts(source: &Endpoint) -> Result<Vec<Incident>, Error> {
    let excluded: Vec<String> = serde_json::from_str(
        &std::env::var("HOMELAB_DASHBOARD_ALERT_EXCLUDED_NAMES")
            .unwrap_or_else(|_| r#"["Watchdog"]"#.into()),
    )?;
    if excluded.len() > 100 || excluded.iter().any(|s| s.is_empty() || !bounded(s, 200)) {
        return Err(Error::bad("Invalid excluded alert names."));
    }
    let mut url = source.url("/api/v2/alerts")?;
    url.query_pairs_mut().extend_pairs([
        ("active", "true"),
        ("silenced", "true"),
        ("inhibited", "true"),
        ("unprocessed", "true"),
    ]);
    let rows: Vec<Alert> = source.read(url).await?;
    if rows.len() > 1000 {
        return Err(failed());
    }
    let base = url::Url::parse(&source.raw).map_err(|_| failed())?;
    let mut seen = HashSet::new();
    let mut alerts = Vec::new();
    for alert in rows {
        let l = alert.labels;
        let started = DateTime::parse_from_rfc3339(&alert.starts_at)
            .map_err(|_| failed())?
            .to_utc();
        let _ = alert.ends_at;
        if !(16..=64).contains(&alert.fingerprint.len())
            || !alert
                .fingerprint
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            || l.alertname.is_empty()
            || !bounded(&l.alertname, 200)
            || [&l.host, &l.service, &l.component, &l.severity]
                .into_iter()
                .flatten()
                .any(|s| !bounded(s, 200))
            || !matches!(
                alert.status.state.as_str(),
                "unprocessed" | "active" | "suppressed"
            )
        {
            return Err(failed());
        }
        if excluded.contains(&l.alertname) {
            continue;
        }
        let key = hash_identity(&(
            base.as_str().trim_end_matches('/'),
            &alert.fingerprint,
            &alert.starts_at,
        ))?;
        if !seen.insert(key.clone()) {
            return Err(failed());
        }
        let severity = match l.severity.as_deref() {
            Some("critical" | "error") => "error",
            Some("warning" | "warn") => "warning",
            _ => "info",
        };
        alerts.push(Incident {
            key,
            name: l.alertname,
            host: l.host,
            service: l.service.or(l.component),
            severity,
            state: if alert.status.state == "suppressed" {
                "suppressed"
            } else {
                "active"
            },
            started,
        });
    }
    Ok(alerts)
}

pub(super) async fn sync(
    pool: &PgPool,
    claim: &Claim,
    source: &Endpoint,
) -> Result<(), Error> {
    let alerts = read_alerts(source).await?;
    let mut tx = claim.transaction(pool).await?;
    let current=sqlx::query("SELECT id,source_key,name,host,state FROM operational_incidents WHERE state!='resolved' FOR UPDATE").fetch_all(&mut *tx).await?;
    let mut old = HashMap::<String, String>::new();
    for row in &current {
        old.insert(row.try_get("source_key")?, row.try_get("state")?);
    }
    let mut keys = HashSet::new();
    for a in alerts {
        let inserted=sqlx::query("INSERT INTO operational_incidents(id,source_key,name,host,service,severity,state,started_at) VALUES($1,$2,$3,$4,$5,$6,$7,$8) ON CONFLICT(source_key) DO NOTHING")
            .bind(Uuid::now_v7()).bind(&a.key).bind(&a.name).bind(&a.host).bind(&a.service).bind(a.severity).bind(a.state).bind(a.started).execute(&mut *tx).await?;
        if inserted.rows_affected() == 1 {
            let host = a
                .host
                .as_ref()
                .filter(|s| !s.is_empty())
                .map(|h| format!(" on {h}"))
                .unwrap_or_default();
            publish_notification(
                &mut tx,
                "alerts",
                &Publication {
                    key: format!("{}:opened", a.key),
                    title: a.name.chars().take(160).collect(),
                    message: format!("Monitoring reported {}{host}.", a.name),
                    severity: a.severity.into(),
                    destination: Some("alerts".into()),
                },
                None,
            )
            .await?;
        }
        let id:Uuid=sqlx::query_scalar("UPDATE operational_incidents SET state=$1,resolved_at=NULL,observed_at=now() WHERE source_key=$2 RETURNING id").bind(a.state).bind(&a.key).fetch_one(&mut *tx).await?;
        if old.get(&a.key).is_none_or(|state| state != a.state) {
            crate::events::append(
                &mut tx,
                "system:operations",
                &format!("alerts.{}", a.state),
                &id.to_string(),
            )
            .await?;
        }
        keys.insert(a.key);
    }
    for r in current {
        let key: String = r.try_get("source_key")?;
        if keys.contains(&key) {
            continue;
        }
        let id: Uuid = r.try_get("id")?;
        let name: &str = r.try_get("name")?;
        let host = r
            .try_get::<Option<String>, _>("host")?
            .filter(|s| !s.is_empty())
            .map(|h| format!(" on {h}"))
            .unwrap_or_default();
        sqlx::query("UPDATE operational_incidents SET state='resolved',resolved_at=now(),observed_at=now() WHERE id=$1")
            .bind(id).execute(&mut *tx).await?;
        crate::events::append(
            &mut tx,
            "system:operations",
            "alerts.resolved",
            &id.to_string(),
        )
        .await?;
        publish_notification(
            &mut tx,
            "alerts",
            &Publication {
                key: format!("{key}:resolved"),
                title: format!("Resolved: {name}").chars().take(160).collect(),
                message: format!("Monitoring no longer reports {name}{host} as active."),
                severity: "success".into(),
                destination: Some("alerts".into()),
            },
            None,
        )
        .await?;
    }
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('alerts','{}',now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
