use super::http::{Endpoint, failed};
use crate::Error;
use serde::Deserialize;
use std::collections::BTreeMap;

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
    pub fn record(&mut self, name: &str, sample: Sample) {
        let value = sample.value.1.parse::<f64>().ok().filter(|n| n.is_finite());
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
    pub fn app_fresh(&self, host: &str, now: f64) -> bool {
        self.exporter(host, "node")
            && self.measure("homelab_app_collector_success", &[("host", host)])
                == Some(1.0)
            && self
                .measure("homelab_app_last_run_timestamp_seconds", &[("host", host)])
                .is_some_and(|v| (-60.0..180.0).contains(&(now - v)))
    }
    pub fn live(rows: Vec<Sample>, now: f64) -> Self {
        let mut values = BTreeMap::new();
        for sample in rows {
            if let Some(name) = sample.metric.get("__name__") {
                let value = sample.value.1.parse::<f64>().ok().filter(|n| {
                    n.is_finite() && *n >= 0.0 && now - sample.value.0 < 180.0
                });
                values
                    .entry(name.clone())
                    .or_insert_with(Vec::new)
                    .push((sample.metric, value));
            }
        }
        Self(values)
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
            value.filter(|v| *v >= 0.0)
        }
    }
}
