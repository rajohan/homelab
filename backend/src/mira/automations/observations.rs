//! Project only identifiers, time, status and numbers. No raw log, report, file,
//! alert description or job payload enters an investigation prompt.
use super::{conditions::Severity, schedule::Event, *};
use chrono::Duration;
use std::collections::BTreeSet;

pub(super) struct Observation {
    pub id: String,
    pub scope: String,
    pub names: Vec<String>,
    pub at: DateTime<Utc>,
    pub severity: Option<Severity>,
    pub usage: Option<f64>,
    pub occurrence: Option<String>,
}

#[derive(Default)]
pub(super) struct Reading {
    pub current: BTreeSet<String>,
    pub matches: Vec<Observation>,
}

fn observation(
    row: &Value,
    scope: &str,
    fields: &[&str],
    at: DateTime<Utc>,
) -> Option<Observation> {
    let id = row["id"].as_str()?.to_owned();
    let mut names = vec![id.clone()];
    names.extend(
        fields
            .iter()
            .filter_map(|name| row[*name].as_str().map(str::to_owned)),
    );
    Some(Observation {
        id,
        scope: scope.into(),
        names,
        at,
        severity: None,
        usage: None,
        occurrence: None,
    })
}

fn inventory(input: &Value, at: DateTime<Utc>, event: Event) -> Reading {
    let mut reading = Reading::default();
    let groups: &[(&str, &[&str])] = match event {
        Event::ApplicationUnhealthy => &[("applications", &["host", "project", "name"])],
        Event::StorageThreshold => &[
            ("filesystems", &["host", "mount"]),
            ("storage", &["node", "name"]),
        ],
        Event::BackupFailed => &[("backups", &["host", "task"])],
        _ => return reading,
    };
    for (group, fields) in groups {
        let Some(rows) = input[*group].as_array() else {
            continue;
        };
        for row in rows {
            let Some(mut o) = observation(row, group, fields, at) else {
                continue;
            };
            o.scope = format!("{group}:{}", o.id);
            let matched = match event {
                Event::StorageThreshold => {
                    let (Some(size), Some(used)) =
                        (row["size"].as_f64(), row["used"].as_f64())
                    else {
                        continue;
                    };
                    if size <= 0. || used < 0. {
                        continue;
                    }
                    o.usage = Some(used / size * 100.);
                    true
                }
                Event::BackupFailed => match row["state"].as_str() {
                    Some("failed") => {
                        o.occurrence = row["lastFailureAt"].as_str().map(str::to_owned);
                        true
                    }
                    Some("disabled" | "healthy" | "overdue" | "running") => false,
                    _ => continue,
                },
                _ => match row["state"].as_str() {
                    Some("unhealthy") => true,
                    Some("stopped" | "healthy") => false,
                    _ => continue,
                },
            };
            reading.current.insert(o.scope.clone());
            if matched {
                reading.matches.push(o)
            }
        }
    }
    reading
}

pub(super) async fn read(
    tx: &mut Tx<'_>,
    event: Event,
    now: DateTime<Utc>,
) -> Result<Reading, Error> {
    let mut reading = Reading::default();
    match event {
        Event::IncidentOpened | Event::IncidentResolved | Event::JobFailed => {
            // Active incidents survive collection failures. Without a fresh
            // complete observation we can neither start work nor infer recovery.
            if event == Event::IncidentOpened
                && !sqlx::query_scalar::<_, bool>(
                    "SELECT EXISTS(SELECT FROM operation_snapshots WHERE key='alerts'
                     AND captured_at BETWEEN $1::timestamptz-interval '3 minutes'
                     AND $1+interval '1 minute')",
                )
                .bind(now)
                .fetch_one(&mut **tx)
                .await?
            {
                return Ok(reading);
            }
            let query = match event {
                Event::IncidentOpened => {
                    "SELECT id,started_at,name,host,service,severity FROM operational_incidents WHERE state='active' AND started_at BETWEEN $1 AND $2 ORDER BY started_at,id"
                }
                Event::IncidentResolved => {
                    "SELECT id,resolved_at,name,host,service,severity FROM operational_incidents WHERE state='resolved' AND resolved_at BETWEEN $1 AND $2 ORDER BY resolved_at,id"
                }
                _ => {
                    "SELECT id,finished_at,action,label,NULL::text,NULL::text FROM job_runs WHERE state IN ('failed','timed_out') AND finished_at BETWEEN $1 AND $2 ORDER BY finished_at,id"
                }
            };
            reading.current.insert(String::new());
            let rows = sqlx::query(query)
                .bind(now - Duration::days(1))
                .bind(now)
                .fetch_all(&mut **tx)
                .await?;
            for row in rows {
                let id = row.get::<Uuid, _>(0).to_string();
                let mut names = vec![id.clone(), row.get(2)];
                names.extend(
                    [row.get::<Option<String>, _>(3), row.get(4)]
                        .into_iter()
                        .flatten(),
                );
                let severity = match row.get::<Option<&str>, _>(5) {
                    Some("error") => Some(Severity::Error),
                    Some("warning") => Some(Severity::Warning),
                    Some("info") => Some(Severity::Info),
                    _ => None,
                };
                reading.matches.push(Observation {
                    id,
                    scope: String::new(),
                    names,
                    at: row.get(1),
                    severity,
                    usage: None,
                    occurrence: None,
                });
            }
        }
        Event::ApplicationUnhealthy | Event::StorageThreshold | Event::BackupFailed => {
            let key = if event == Event::BackupFailed {
                "backups"
            } else {
                "infrastructure.inventory"
            };
            if let Some((value,at))=sqlx::query_as::<_,(Value,DateTime<Utc>)>(
            "SELECT value,captured_at FROM operation_snapshots WHERE key=$1 AND captured_at BETWEEN $2::timestamptz-interval '3 minutes' AND $2+interval '1 minute'")
            .bind(key).bind(now).fetch_optional(&mut **tx).await?{
                reading=inventory(&value,at,event);
            }
        }
        Event::ConfigurationDrift | Event::SecurityUpdate => {
            for (source, at, matched) in
                crate::ops::update_signals(tx, event == Event::SecurityUpdate).await?
            {
                reading.current.insert(source.clone());
                if matched {
                    reading.matches.push(Observation {
                        scope: source.clone(),
                        names: vec![source.clone()],
                        id: source,
                        at,
                        severity: None,
                        usage: None,
                        occurrence: None,
                    });
                }
            }
        }
        _ => (),
    }
    Ok(reading)
}
