//! Conditional capacity estimates from existing gauges. No storage actions or additional snapshots.
mod trend;

use super::{
    http::{Endpoint, failed},
    inventory,
    metrics::{self, Samples},
};
use crate::Error;
use chrono::{SecondsFormat, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use tokio::{sync::Mutex, time::Instant};

const DAYS: usize = 28;

#[derive(Clone, Copy, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Group {
    Pools,
    Filesystems,
    Databases,
    Dumps,
}

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(super) struct Request {
    group: Group,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(super) struct Forecast {
    captured_at: String,
    resources: Vec<Resource>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
struct Resource {
    id: String,
    host: String,
    name: String,
    detail: String,
    current: Option<Reading>,
    history: Vec<Option<f64>>,
    trend: trend::Trend,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
struct Reading {
    used: f64,
    available: Option<f64>,
    limit: Option<f64>,
}

impl Reading {
    fn bounded(used: f64, limit: f64, available: f64) -> Option<Self> {
        (limit > 0.0
            && (0.0..=limit).contains(&used)
            && (0.0..=limit).contains(&available))
        .then_some(Self {
            used,
            limit: Some(limit),
            available: Some(available),
        })
    }
}

#[derive(Default)]
struct Observation {
    host: String,
    name: String,
    detail: String,
    reading: Option<Reading>,
}

impl Group {
    fn selector(self) -> &'static str {
        match self {
            Self::Pools => {
                r#"{job="pve",__name__=~"up|pve_storage_info|pve_up|pve_disk_(usage|size)_bytes"}"#
            }
            Self::Filesystems => {
                r#"{job=~"node|homeassistant",__name__=~"up|node_filesystem_((size|avail|free)_bytes|device_error|readonly)|homeassistant_(sensor_data_size_gib|entity_available)",entity=~"sensor.system_monitor_disk_(use|free)_.*|"}"#
            }
            Self::Databases => {
                r#"{job="node",host="db",__name__=~"up|homelab_host_health_(last_run_timestamp_seconds|collector_success)|homelab_database_size_bytes"}"#
            }
            Self::Dumps => {
                r#"{job="node",host="db",__name__=~"up|homelab_host_health_(last_run_timestamp_seconds|collector_success)|homelab_backup_(last_success_timestamp_seconds|last_completed_success|max_age_seconds)|homelab_database_backup_(limit_)?bytes"}"#
            }
        }
    }
}

// Preserve the inventory's identities, exporter checks and filesystem exclusions.
// Available space can be lower than total minus used on a reserved filesystem.
fn storage(rows: Vec<Value>, pools: bool) -> Vec<(String, Observation)> {
    rows.into_iter()
        .filter_map(|row| {
            let id = row["id"].as_str()?.to_owned();
            let name = row[if pools { "name" } else { "mount" }]
                .as_str()?
                .to_owned();
            let host = row[if pools { "node" } else { "host" }]
                .as_str()?
                .to_owned();
            let detail = if pools {
                row["type"].as_str()?.to_owned()
            } else {
                format!("{} · {}", row["device"].as_str()?, row["type"].as_str()?)
            };
            let reading = (|| {
                let size = row["size"].as_f64()?;
                let used = row["used"].as_f64()?;
                let available = if pools {
                    (row["state"] == "healthy").then_some(size - used)?
                } else {
                    if row["readOnly"] != false && row["device"] != inventory::HA_MONITOR
                    {
                        return None;
                    }
                    row["available"].as_f64()?
                };
                Reading::bounded(used, size, available)
            })();
            Some((
                id,
                Observation {
                    name,
                    host,
                    detail,
                    reading,
                },
            ))
        })
        .collect()
}

fn dump_is_current(s: &Samples, now: f64) -> bool {
    let task = [("host", "db"), ("task", "db-selected-logical")];
    let read = |key| s.measure(key, &task);
    s.host_collector("db", "backup-unit")
        && read("homelab_backup_last_completed_success") == Some(1.0)
        && read("homelab_backup_last_success_timestamp_seconds")
            .zip(read("homelab_backup_max_age_seconds"))
            .is_some_and(|(at, limit)| {
                at > 0.0 && limit > 0.0 && (-60.0..=limit).contains(&(now - at))
            })
}

fn databases(s: &Samples, now: f64, dump: bool) -> Vec<(String, Observation)> {
    let (metric, key, collector) = if dump {
        ("homelab_database_backup_bytes", "item", "backup-manifest")
    } else {
        ("homelab_database_size_bytes", "database", "database-sizes")
    };
    let ok = s.host_health_fresh("db", now)
        && s.host_collector("db", collector)
        && (!dump || dump_is_current(s, now));
    s.labels(metric)
        .filter_map(|labels| {
            let name = labels.get(key).filter(|s| !s.is_empty())?;
            let keys = [("host", "db"), (key, name.as_str())];
            let reading = s.measure(metric, &keys).filter(|_| ok).and_then(|used| {
                if dump {
                    let limit =
                        s.measure("homelab_database_backup_limit_bytes", &keys)?;
                    (limit > 0.0).then_some(Reading {
                        used,
                        limit: Some(limit),
                        available: Some((limit - used).max(0.0)),
                    })
                } else {
                    Some(Reading {
                        used,
                        available: None,
                        limit: None,
                    })
                }
            });
            let detail = if !dump {
                "PostgreSQL"
            } else if name == "set" {
                "Complete set"
            } else {
                "Logical dump"
            };
            Some((
                name.clone(),
                Observation {
                    name: name.clone(),
                    host: "db".into(),
                    detail: detail.into(),
                    reading,
                },
            ))
        })
        .collect()
}

fn forecast(group: Group, end: i64, days: [Samples; DAYS]) -> Result<Forecast, Error> {
    let mut series = BTreeMap::<String, (Observation, [Option<Reading>; DAYS])>::new();
    for (i, day) in days.iter().enumerate() {
        let now = (end - (DAYS - 1 - i) as i64 * 86_400) as f64;
        let rows = match group {
            Group::Pools => storage(inventory::pools(day), true),
            Group::Filesystems => storage(inventory::filesystems(day), false),
            Group::Databases => databases(day, now, false),
            Group::Dumps => databases(day, now, true),
        };
        let mut seen = std::collections::BTreeSet::new();
        for (id, row) in rows {
            let duplicate = !seen.insert(id.clone());
            let (meta, values) = series
                .entry(id)
                .or_insert_with(|| (Observation::default(), [None; DAYS]));
            if row.detail != meta.detail || row.host != meta.host || row.name != meta.name
            {
                values.fill(None);
            }
            values[i] = if duplicate { None } else { row.reading };
            *meta = row;
        }
    }
    if series.len() > 512 {
        return Err(failed());
    }
    let resources = series
        .into_iter()
        .map(|(id, (row, values))| Resource {
            id,
            host: row.host,
            name: row.name,
            detail: row.detail,
            current: values[DAYS - 1],
            history: values.iter().map(|item| item.map(|r| r.used)).collect(),
            trend: trend::estimate(&values),
        })
        .collect();
    Ok(Forecast {
        captured_at: chrono::DateTime::from_timestamp(end, 0)
            .ok_or_else(failed)?
            .to_rfc3339_opts(SecondsFormat::Secs, true),
        resources,
    })
}

pub(super) async fn read(input: Value) -> Result<Value, Error> {
    let Request { group } = serde_json::from_value(input)?;
    if matches!(group, Group::Dumps) && !crate::has_grant("backups:read") {
        return Err(Error::forbidden("Backup read access required."));
    }
    let source = Endpoint::optional("METRICS")?.ok_or_else(|| {
        Error::precondition("Historical metrics have not been configured.")
    })?;
    // One bounded daily query per group, shared by the web and tool callers.
    // Check access before serving even an already cached backup estimate.
    static CACHE: [Mutex<Option<(Instant, Value)>>; 4] =
        [const { Mutex::const_new(None) }; 4];
    let mut cache = CACHE[group as usize].lock().await;
    if let Some((since, value)) = &*cache
        && since.elapsed() < Duration::from_secs(60)
    {
        return Ok(value.clone());
    }
    let end = Utc::now().timestamp() - 30;
    let days = metrics::daily(&source, group.selector(), end).await?;
    let value = json!(forecast(group, end, days)?);
    *cache = Some((Instant::now(), value.clone()));
    Ok(value)
}
