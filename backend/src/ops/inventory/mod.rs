mod catalog;
mod hosts;
mod resources;
mod retention;

pub(super) use resources::{HA_MONITOR, filesystems, pools};

use super::{
    history,
    http::{Endpoint, failed},
    metrics::{self, Labels, Samples},
};
use crate::Error;
use chrono::{SecondsFormat, Utc};
use futures_util::{StreamExt, TryStreamExt, stream};
use serde_json::{Value, json};
use sqlx::PgPool;
use std::{
    sync::{Arc, OnceLock},
    time::Duration,
};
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
    let mut requests = stream::iter(0..catalog::QUERIES.len())
        .map(|i| async move {
            let (name, query) = &catalog::QUERIES[i];
            let rows = metrics::instant(source, query, true, None).await?;
            Ok::<_, Error>((name.as_deref(), rows))
        })
        .buffered(4);
    while let Some((name, rows)) = requests.try_next().await? {
        let now = Utc::now().timestamp_millis() as f64 / 1000.0;
        for row in rows {
            samples.record(name, row, now);
        }
    }
    let now = Utc::now();
    let seconds = now.timestamp_millis() as f64 / 1000.0;
    let mut data = resources::build(&samples, seconds);
    data["hosts"] = Value::Array(hosts::build(&samples, &previous["hosts"], seconds));
    data["capturedAt"] = json!(now.to_rfc3339_opts(SecondsFormat::Millis, true));
    retention::apply(&mut data, previous, &samples, seconds);
    Ok(data)
}
#[derive(Default)]
struct Cache {
    last: Option<Arc<Value>>,
    since: Option<Instant>,
    failed: bool,
}
pub(super) async fn read(pool: &PgPool) -> Result<Option<Arc<Value>>, Error> {
    let Some(source) = Endpoint::optional("METRICS")? else {
        let mut saved = history::saved(pool).await?;
        // A snapshot written before a collection existed has no entry for it.
        if let Some(Value::Object(inventory)) = &mut saved {
            inventory.entry("power").or_insert_with(|| json!([]));
        }
        return Ok(saved.map(Arc::new));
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
        None => Arc::new(history::saved(pool).await?.unwrap_or(Value::Null)),
    };
    let result =
        tokio::time::timeout(Duration::from_secs(10), collect(&source, &previous))
            .await
            .map_err(|_| failed())
            .and_then(|v| v)
            .map(Arc::new);
    cache.since = Some(Instant::now());
    cache.failed = result.is_err();
    if let Ok(ref value) = result {
        cache.last = Some(value.clone());
    }
    result.map(Some)
}
