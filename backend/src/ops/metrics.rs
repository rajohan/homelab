use super::http::{Endpoint, failed};
use crate::Error;
use serde::Deserialize;
use std::collections::BTreeMap;

const SAMPLE_AGE: std::ops::Range<f64> = -60.0..180.0;

pub(super) fn fresh(now: f64, at: f64) -> bool {
    SAMPLE_AGE.contains(&(now - at))
}

pub(super) fn while_fresh(value: &str, join: &str, age: &str) -> String {
    format!(
        "{value} {join} ({age} < {}) {join} ({age} >= {})",
        SAMPLE_AGE.end, SAMPLE_AGE.start
    )
}

pub(super) fn app_rates(selector: &str, native: bool, historical: bool) -> [String; 5] {
    let (rate, window) = if historical {
        ("rate", "5m")
    } else {
        ("irate", "1m")
    };
    let metric = |name: &str, family: &str| {
        if native {
            let running = format!("homelab_native_unit_running{{{selector}}} == 1");
            let sum = format!(
                "sum by(host,project,service) ({rate}(homelab_native_unit_{name}{{{selector}}}[{window}]) and on(host,project,service,unit) ({running}))"
            );
            if family == "cpu" {
                format!("100 * {sum}")
            } else {
                format!(
                    "{sum} and on(host,project,service) (homelab_native_{family}_available{{{selector}}} == 1)"
                )
            }
        } else {
            let r = format!("{rate}(homelab_container_{name}{{{selector}}}[{window}])");
            if family == "cpu" {
                format!("100 * {r}")
            } else {
                r
            }
        }
    };
    [
        metric("cpu_usage_seconds_total", "cpu"),
        metric("network_rx_bytes_total", "network"),
        metric("network_tx_bytes_total", "network"),
        metric("block_read_bytes_total", "block"),
        metric("block_write_bytes_total", "block"),
    ]
}

pub(super) type Labels = BTreeMap<String, String>;
#[derive(Deserialize)]
pub struct Sample {
    pub metric: Labels,
    pub value: (f64, String),
}
#[derive(Deserialize)]
struct Response<T> {
    status: String,
    data: Data<T>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data<T> {
    result_type: String,
    result: Vec<T>,
}
#[derive(Deserialize)]
struct MatrixSample {
    #[serde(default)]
    metric: Labels,
    values: Vec<(f64, String)>,
}
fn query_url(
    source: &Endpoint,
    query: &str,
    live: bool,
    at: Option<i64>,
) -> Result<url::Url, Error> {
    let mut url = source.url("/api/v1/query")?;
    {
        let mut params = url.query_pairs_mut();
        params.append_pair("query", query);
        if live {
            params.append_pair("latency_offset", "1s");
        }
        if let Some(time) = at {
            params.append_pair("time", &time.to_string());
        }
    }
    Ok(url)
}

pub(super) async fn instant(
    source: &Endpoint,
    query: &str,
    live: bool,
    at: Option<i64>,
) -> Result<Vec<Sample>, Error> {
    let response: Response<Sample> =
        source.read(query_url(source, query, live, at)?).await?;
    if response.status != "success"
        || response.data.result_type != "vector"
        || response.data.result.len() > 8000
    {
        return Err(failed());
    }
    Ok(response.data.result)
}

/// These chart and availability expressions each select one saved resource.
pub(super) async fn matrix(
    source: &Endpoint,
    query: &str,
    at: Option<i64>,
    limit: usize,
) -> Result<Vec<(f64, String)>, Error> {
    let mut response: Response<MatrixSample> =
        source.read(query_url(source, query, false, at)?).await?;
    if response.status != "success"
        || response.data.result_type != "matrix"
        || response.data.result.len() > 1
    {
        return Err(failed());
    }
    let values = response
        .data
        .result
        .pop()
        .map(|series| series.values)
        .unwrap_or_default();
    if values.len() > limit {
        return Err(failed());
    }
    Ok(values)
}

#[derive(Default)]
pub(super) struct Samples(BTreeMap<String, Vec<(Labels, Option<f64>)>>);

pub(super) async fn aggregate(
    source: &Endpoint,
    query: &str,
) -> Result<Option<u64>, Error> {
    #[derive(Deserialize)]
    struct Aggregate {
        value: (f64, String),
    }
    let r: Response<Aggregate> = source
        .read_bounded(query_url(source, query, false, None)?, 65_536)
        .await?;
    if r.status != "success" || r.data.result_type != "vector" || r.data.result.len() > 1
    {
        return Err(failed());
    }
    r.data
        .result
        .into_iter()
        .next()
        .map(|r| {
            r.value
                .1
                .parse::<f64>()
                .ok()
                .filter(|v| {
                    v.is_finite()
                        && v.fract() == 0.0
                        && *v >= 0.0
                        && *v <= 9_007_199_254_740_991.0
                })
                .map(|v| v as u64)
                .ok_or_else(failed)
        })
        .transpose()
}
impl Samples {
    pub fn record(&mut self, name: Option<&str>, sample: Sample, now: f64) {
        let Some(name) =
            name.or_else(|| sample.metric.get("__name__").map(String::as_str))
        else {
            return;
        };
        let value = sample
            .value
            .1
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite() && *n >= 0.0 && fresh(now, sample.value.0));
        self.0
            .entry(name.to_owned())
            .or_default()
            .push((sample.metric, value));
    }
    pub fn rows(&self, name: &str) -> impl Iterator<Item = (&Labels, Option<f64>)> {
        self.0.get(name).into_iter().flatten().map(|(l, v)| (l, *v))
    }
    pub fn exporter(&self, host: &str, job: &str) -> bool {
        self.measure("up", &[("host", host), ("job", job)]) == Some(1.0)
    }
    /// Node exporter can keep serving a collector's last text file after it stops.
    pub fn host_health_fresh(&self, host: &str, now: f64) -> bool {
        self.exporter(host, "node")
            && self
                .measure(
                    "homelab_host_health_last_run_timestamp_seconds",
                    &[("host", host)],
                )
                .is_some_and(|at| fresh(now, at))
    }
    pub fn host_collector(&self, host: &str, section: &str) -> bool {
        self.measure(
            "homelab_host_health_collector_success",
            &[("host", host), ("collector", section)],
        ) == Some(1.0)
    }
    pub fn app_fresh(&self, host: &str, now: f64) -> bool {
        self.exporter(host, "node")
            && self.measure("homelab_app_collector_success", &[("host", host)])
                == Some(1.0)
            && self
                .measure("homelab_app_last_run_timestamp_seconds", &[("host", host)])
                .is_some_and(|v| fresh(now, v))
    }
    pub fn live(rows: Vec<Sample>, now: f64) -> Self {
        let mut samples = Self::default();
        for row in rows {
            samples.record(None, row, now);
        }
        samples
    }
    pub fn labels(&self, metric: &str) -> impl Iterator<Item = &Labels> {
        self.0
            .get(metric)
            .into_iter()
            .flatten()
            .map(|(labels, _)| labels)
    }
    pub fn measure(&self, name: &str, labels: &[(&str, &str)]) -> Option<f64> {
        let mut matches = self.0.get(name)?.iter().filter(|(metric, _)| {
            labels
                .iter()
                .all(|(k, v)| metric.get(*k).map(String::as_str) == Some(*v))
        });
        let (_, value) = matches.next()?;
        if matches.next().is_some() {
            None
        } else {
            *value
        }
    }
}

/// Evaluate all selected gauges on one daily grid. A bounded rollup is important:
/// the implicit lookback for a one-day step can carry yesterday's gauge across a gap.
pub(super) async fn daily<const N: usize>(
    source: &Endpoint,
    selector: &str,
    end: i64,
) -> Result<[Samples; N], Error> {
    const DAY: i64 = 86_400;
    let start = end - (N as i64 - 1) * DAY;
    let query = format!("(last_over_time({selector}[3m]))[{}d:1d]", N - 1);
    let mut url = query_url(source, &query, false, Some(end))?;
    url.query_pairs_mut()
        .append_pair("deny_partial_response", "1");
    let response: Response<MatrixSample> = source.read(url).await?;
    if response.status != "success"
        || response.data.result_type != "matrix"
        || response.data.result.len() > 2000
    {
        return Err(failed());
    }
    let mut days = std::array::from_fn(|_| Samples::default());
    for series in response.data.result {
        if series.values.len() > N || !series.metric.contains_key("__name__") {
            return Err(failed());
        }
        for (at, raw) in series.values {
            if !(start as f64..=end as f64).contains(&at)
                || (at - start as f64) % DAY as f64 != 0.0
            {
                return Err(failed());
            }
            let day = ((at as i64 - start) / DAY) as usize;
            days[day].record(
                None,
                Sample {
                    metric: series.metric.clone(),
                    value: (at, raw),
                },
                at,
            );
        }
    }
    Ok(days)
}
