use super::Claim;
use crate::{
    Error,
    ops::{
        Publication, delivery,
        http::{Endpoint, failed, hash_identity},
        publish_notification,
    },
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{PgPool, Row};
use std::collections::HashSet;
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
    labels: Option<RuleLabels>,
    #[serde(default)]
    duration: f64,
}
// Read just the severity. Do not persist the label set or infer a host from a rule group.
#[derive(Deserialize)]
struct RuleLabels {
    severity: Option<String>,
}

fn severity(label: Option<&str>) -> &'static str {
    match label {
        Some("critical" | "error") => "error",
        Some("warning" | "warn") => "warning",
        _ => "info",
    }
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
    // A bad incident configuration must not hide the rule inventory.
    let excluded = excluded_names().ok();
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
            let candidate = excluded
                .as_ref()
                .is_some_and(|names| !names.contains(&r.name))
                && severity(
                    r.labels
                        .as_ref()
                        .and_then(|labels| labels.severity.as_deref()),
                ) != "error";
            rows.push(json!({
                "id":id,"name":r.name,"group":g.name,"state":state,"health":health,
                "lastEvaluationAt":at.map(|t|t.to_rfc3339_opts(SecondsFormat::Millis,true)),
                "intervalSeconds":g.interval,"durationSeconds":r.duration,
                "deferralCandidate":candidate,
            }));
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
    #[serde(rename = "endsAt")]
    _ends_at: DateTime<Utc>,
    status: Status,
}
#[derive(Deserialize)]
struct Status {
    state: String,
    #[serde(default, rename = "silencedBy")]
    silences: Vec<String>,
    #[serde(default, rename = "inhibitedBy")]
    inhibitions: Vec<String>,
}
#[derive(Deserialize)]
struct Labels {
    alertname: String,
    host: Option<String>,
    service: Option<String>,
    component: Option<String>,
    severity: Option<String>,
    check: Option<String>,
    name: Option<String>,
    job: Option<String>,
    source_host: Option<String>,
}
impl Labels {
    fn service(&self) -> Option<&String> {
        match self.alertname.as_str() {
            "CriticalServiceInactive" => self.name.as_ref(),
            "MonitoringComponentUnavailable" => self.job.as_ref(),
            _ => None,
        }
        .or(self.service.as_ref())
        .or(self.component.as_ref())
    }

    fn get(&self, key: &str) -> &str {
        match key {
            "alertname" => &self.alertname,
            "host" => self.host.as_deref().unwrap_or_default(),
            "service" => self.service.as_deref().unwrap_or_default(),
            "component" => self.component.as_deref().unwrap_or_default(),
            "check" => self.check.as_deref().unwrap_or_default(),
            "name" => self.name.as_deref().unwrap_or_default(),
            "job" => self.job.as_deref().unwrap_or_default(),
            "source_host" => self.source_host.as_deref().unwrap_or_default(),
            _ => "",
        }
    }
}
struct Incident {
    key: String,
    labels: Labels,
    status: Status,
    severity: &'static str,
    started: DateTime<Utc>,
}

/// No active alerts is a valid result. Never synchronize incidents during a check.
pub(super) async fn check_alerts(source: &Endpoint) -> Result<(), Error> {
    read_alerts(source).await.map(|_| ())
}

fn excluded_names() -> Result<Vec<String>, Error> {
    let excluded: Vec<String> = serde_json::from_str(
        &std::env::var("HOMELAB_DASHBOARD_ALERT_EXCLUDED_NAMES")
            .unwrap_or_else(|_| r#"["Watchdog"]"#.into()),
    )?;
    if excluded.len() > 100 || excluded.iter().any(|s| s.is_empty() || !bounded(s, 200)) {
        return Err(Error::bad("Invalid excluded alert names."));
    }
    Ok(excluded)
}

async fn read_alerts(source: &Endpoint) -> Result<Vec<Incident>, Error> {
    let excluded = excluded_names()?;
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
        if !(16..=64).contains(&alert.fingerprint.len())
            || !alert
                .fingerprint
                .bytes()
                .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
            || l.alertname.is_empty()
            || !bounded(&l.alertname, 200)
            || [
                &l.host,
                &l.service,
                &l.component,
                &l.severity,
                &l.name,
                &l.job,
                &l.check,
                &l.source_host,
            ]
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
        alerts.push(Incident {
            key,
            severity: severity(l.severity.as_deref()),
            labels: l,
            status: alert.status,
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
    // The snapshot:alerts lease serializes full observations. Validate the entire
    // response above before treating a missing episode as resolved.
    let quiet = delivery::quiet_rules(&mut tx).await?;
    let mut pending =
        delivery::Pending::load(&mut tx, "notifications.pending.alerts").await?;
    // A global phone mute must not turn incidents into suppressed ones on the dashboard.
    let phone=sqlx::query_scalar::<_,Option<String>>("SELECT value->>'silence' FROM operation_snapshots WHERE key='notifications.monitor'")
        .fetch_optional(&mut *tx).await?.flatten();
    let mut keys = Vec::with_capacity(alerts.len());
    for a in alerts {
        let state = if a.status.state == "suppressed"
            && !(a.status.inhibitions.is_empty()
                && matches!(a.status.silences.as_slice(), [id] if Some(id)==phone.as_ref()))
        {
            "suppressed"
        } else {
            "active"
        };
        let l = &a.labels;
        let covered = quiet.iter().any(|(start, rules)| {
            *start <= a.started
                && rules
                    .iter()
                    .any(|rule| rule.iter().all(|c| c.matches(|k| l.get(k))))
        });
        let (id, inserted, changed): (Uuid, bool, bool) = sqlx::query_as(
            "INSERT INTO operational_incidents
                (id,source_key,name,host,service,severity,state,started_at)
            VALUES ($1,$2,$3,$4,$5,$6,$7,$8)
            ON CONFLICT (source_key) DO UPDATE
                SET state=excluded.state,resolved_at=NULL,observed_at=now()
            RETURNING new.id, old.id IS NULL, old.state IS DISTINCT FROM new.state",
        )
        .bind(Uuid::now_v7())
        .bind(&a.key)
        .bind(&l.alertname)
        .bind(&l.host)
        .bind(l.service())
        .bind(a.severity)
        .bind(state)
        .bind(a.started)
        .fetch_one(&mut *tx)
        .await?;
        if pending.announce(&a.key, inserted, covered) {
            let host = l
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
                    title: l.alertname.chars().take(160).collect(),
                    message: format!("Monitoring reported {}{host}.", l.alertname),
                    severity: a.severity.into(),
                    destination: Some("alerts".into()),
                },
                None,
            )
            .await?;
        }
        if changed {
            crate::events::append(
                &mut tx,
                "system:operations",
                &format!("alerts.{state}"),
                &id.to_string(),
            )
            .await?;
        }
        keys.push(a.key);
    }
    let resolved = sqlx::query(
        "UPDATE operational_incidents
            SET state='resolved',resolved_at=now(),observed_at=now()
            WHERE state!='resolved' AND NOT (source_key=ANY($1::text[]))
            RETURNING id,source_key,name,host",
    )
    .bind(&keys)
    .fetch_all(&mut *tx)
    .await?;
    for r in resolved {
        let key: &str = r.try_get("source_key")?;
        let id: Uuid = r.try_get("id")?;
        let name: &str = r.try_get("name")?;
        let host = r
            .try_get::<Option<String>, _>("host")?
            .filter(|s| !s.is_empty())
            .map(|h| format!(" on {h}"))
            .unwrap_or_default();
        crate::events::append(
            &mut tx,
            "system:operations",
            "alerts.resolved",
            &id.to_string(),
        )
        .await?;
        if !pending.resolved(key) {
            continue;
        }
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
    pending.save(&mut tx).await?;
    sqlx::query("INSERT INTO operation_snapshots(key,value,captured_at) VALUES('alerts','{}',now()) ON CONFLICT(key) DO UPDATE SET value=excluded.value,captured_at=excluded.captured_at").execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(())
}
