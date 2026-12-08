mod catalog;
mod hosts;
mod resources;
mod retention;

use super::{
    history,
    http::{Endpoint, failed},
    metrics::{self, Labels, Samples},
};
use crate::Error;
use chrono::{SecondsFormat, Utc};
use futures_util::{TryStreamExt, stream::FuturesOrdered};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{sync::OnceLock, time::Duration};
use tokio::{sync::Mutex, time::Instant};

fn label<'a>(labels: &'a Labels, key: &str) -> Option<&'a str> {
    labels
        .get(key)
        .map(String::as_str)
        .filter(|s| !s.is_empty())
}
fn key(parts: &[&str]) -> String {
    serde_json::to_string(parts).expect("serialize inventory identity")
}
fn state(value: Option<f64>, inactive: &'static str) -> &'static str {
    match value {
        Some(1.0) => "healthy",
        Some(0.0) => inactive,
        _ => "unknown",
    }
}
fn difference(total: Option<f64>, free: Option<f64>) -> Option<f64> {
    total.zip(free).map(|(t, f)| (t - f).max(0.0))
}
pub(super) async fn collect(source: &Endpoint, previous: &Value) -> Result<Value, Error> {
    let mut samples = Samples::default();
    for group in catalog::QUERIES.chunks(4) {
        let mut requests = FuturesOrdered::new();
        for &(name, query) in group {
            requests.push_back(async move {
                Ok::<_, Error>((name, metrics::instant(source, query, true, None).await?))
            });
        }
        while let Some((name, rows)) = requests.try_next().await? {
            for row in rows {
                let metric = if matches!(
                    name,
                    "pve"
                        | "node"
                        | "applications"
                        | "services"
                        | "power"
                        | "containers"
                        | "native"
                ) {
                    label(&row.metric, "__name__").unwrap_or(name)
                } else {
                    name
                }
                .to_owned();
                samples.record(&metric, row);
            }
        }
    }
    let now = Utc::now();
    let seconds = now.timestamp_millis() as f64 / 1000.0;
    let mut data = resources::build(&samples, seconds);
    data["hosts"] = json!(hosts::build(&samples, &previous["hosts"], seconds));
    data["capturedAt"] = json!(now.to_rfc3339_opts(SecondsFormat::Millis, true));
    retention::apply(&mut data, previous, &samples, seconds);
    Ok(data)
}
#[derive(Default)]
struct Cache {
    last: Option<Value>,
    since: Option<Instant>,
    failed: bool,
}
pub(super) async fn read(pool: &PgPool) -> Result<Option<Value>, Error> {
    let Some(source) = Endpoint::optional("METRICS")? else {
        let mut saved = history::saved(pool).await?;
        // A snapshot written before a collection existed has no entry for it.
        if let Some(Value::Object(inventory)) = &mut saved {
            inventory.entry("power").or_insert_with(|| json!([]));
        }
        return Ok(saved);
    };
    // One process serves one configured database and monitor. A single pending collection serves concurrent readers.
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().await;
    if cache
        .since
        .is_some_and(|when| when.elapsed() < Duration::from_secs(5))
    {
        return if cache.failed {
            Err(failed())
        } else {
            Ok(cache.last.clone())
        };
    }
    let previous = match &cache.last {
        Some(v) => v.clone(),
        None => history::saved(pool).await?.unwrap_or(Value::Null),
    };
    let result =
        tokio::time::timeout(Duration::from_secs(10), collect(&source, &previous))
            .await
            .map_err(|_| failed())
            .and_then(|v| v);
    cache.since = Some(Instant::now());
    cache.failed = result.is_err();
    if let Ok(ref value) = result {
        cache.last = Some(value.clone());
    }
    result.map(Some)
}
