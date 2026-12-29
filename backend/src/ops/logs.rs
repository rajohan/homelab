//! Bounded reads of the reviewed, redacted log streams in Loki.
//!
//! Callers choose hosts, services, levels and identifiers; the query text is built here.
//! Loki does not authorize readers, so nothing a caller sends is passed through as LogQL.

pub(super) mod unifi;

use super::{http, object, sha256};
use crate::Error;
use chrono::Utc;
use schemars::{JsonSchema, schema_for};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};

const SECOND: i64 = 1_000_000_000;
const ALL_LOGS: &str = r#"{host=~".+"}"#;
/// Labels that identify a stream. Everything else Loki returns beside them is an
/// identifier the log agents kept as structured metadata.
const FIELDS: [&str; 9] = [
    "method",
    "status",
    "request_id",
    "job_id",
    "run_id",
    "action",
    "outcome",
    "operation",
    "sqlstate",
];

#[derive(Deserialize, JsonSchema, Default)]
pub(super) enum Period {
    #[serde(rename = "15m")]
    Minutes,
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    Six,
    #[default]
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}
impl Period {
    fn seconds(&self) -> i64 {
        match self {
            Self::Minutes => 900,
            Self::Hour => 3600,
            Self::Six => 21600,
            Self::Day => 86400,
            Self::Week => 604800,
        }
    }
}
#[derive(Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub(in crate::ops) struct Cursor {
    pub(in crate::ops) since: String,
    pub(in crate::ops) before: String,
}
fn ns(s: &str) -> Option<i64> {
    (s.len() == 19 && s.bytes().all(|b| b.is_ascii_digit()))
        .then(|| s.parse().ok())
        .flatten()
}
#[derive(Deserialize)]
struct Reply {
    status: String,
    data: Data,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Data {
    result_type: String,
    result: Vec<Stream>,
}
#[derive(Deserialize)]
struct Stream {
    #[serde(alias = "metric")]
    stream: BTreeMap<String, String>,
    values: Vec<Vec<Value>>,
}
pub(super) struct Row {
    pub(super) id: String,
    pub(super) timestamp: String,
    pub(super) message: String,
    labels: Arc<BTreeMap<String, String>>,
}
impl Row {
    pub(super) fn level(&self) -> &str {
        self.labels
            .get("level")
            .or_else(|| self.labels.get("severity"))
            .map_or("info", String::as_str)
    }
}

async fn ask(
    endpoint: &http::Endpoint,
    query: &str,
    start: i64,
    end: i64,
    limit: usize,
) -> Result<Data, Error> {
    let mut url = endpoint.url("/loki/api/v1/query_range")?;
    url.query_pairs_mut()
        .append_pair("query", query)
        .append_pair("start", &start.to_string())
        .append_pair("end", &end.to_string())
        .append_pair("direction", "backward")
        .append_pair("limit", &limit.to_string());
    let reply: Reply = endpoint.read_bounded(url, 2_000_000).await?;
    if reply.status != "success" {
        return Err(http::failed());
    }
    Ok(reply.data)
}

/// Read at most `limit` entries of one query. Structured metadata splits a stream into
/// one result per distinct value, so the number of results is bounded by the entries.
async fn fetch(
    endpoint: &http::Endpoint,
    query: &str,
    start: i64,
    end: i64,
    limit: usize,
) -> Result<Vec<Row>, Error> {
    let data = ask(endpoint, query, start, end, limit).await?;
    entries(data, start, end, limit)
}

fn entries(data: Data, start: i64, end: i64, limit: usize) -> Result<Vec<Row>, Error> {
    if data.result_type != "streams" || data.result.len() > limit {
        return Err(http::failed());
    }
    let mut rows = vec![];
    let mut counts = HashMap::new();
    for stream in data.result {
        let labels = Arc::new(stream.stream);
        let mut tags = labels.iter().collect::<Vec<_>>();
        tags.sort_by_cached_key(|(k, _)| {
            (
                k.to_ascii_lowercase(),
                k.bytes()
                    .map(|b| b.is_ascii_uppercase())
                    .collect::<Vec<_>>(),
            )
        });
        if rows.len() + stream.values.len() > limit {
            return Err(http::failed());
        }
        for value in &stream.values {
            let (Some(timestamp), Some(message)) = (
                value.first().and_then(Value::as_str),
                value.get(1).and_then(Value::as_str),
            ) else {
                return Err(http::failed());
            };
            if ns(timestamp).is_none_or(|n| n < start || n >= end)
                || message.encode_utf16().count() > 16384
            {
                return Err(http::failed());
            }
            let digest = sha256(&serde_json::to_vec(&(&tags, timestamp, message))?);
            let n = counts.entry(digest.clone()).or_insert(0);
            rows.push(Row {
                id: format!("{digest}:{n}"),
                timestamp: timestamp.to_owned(),
                message: message.to_owned(),
                labels: Arc::clone(&labels),
            });
            *n += 1;
        }
    }
    rows.sort_unstable_by(|a, b| {
        b.timestamp.cmp(&a.timestamp).then_with(|| a.id.cmp(&b.id))
    });
    Ok(rows)
}

/// Newest entries first, 200 a page, with a cursor that never splits one timestamp.
pub(super) async fn page(
    endpoint: &http::Endpoint,
    query: &str,
    range: &Period,
    cursor: Option<Cursor>,
) -> Result<(Vec<Row>, Option<Cursor>), Error> {
    let now = Utc::now().timestamp_millis() * 1_000_000;
    let bad = || Error::bad("Log cursor is outside the allowed window.");
    let (start, end) = if let Some(c) = cursor {
        (
            ns(&c.since).ok_or_else(bad)?,
            ns(&c.before).ok_or_else(bad)?,
        )
    } else {
        (now - range.seconds() * SECOND, now)
    };
    if start < now - 169 * 3600 * SECOND
        || end > now + 60 * SECOND
        || end < start
        || end - start > 168 * 3600 * SECOND
    {
        return Err(bad());
    }
    // The unfiltered feed usually fills a page in minutes. Keep its full
    // cursor window and retry the original range if the last hour was quiet.
    let recent = if query == ALL_LOGS {
        start.max(end - Period::Hour.seconds() * SECOND)
    } else {
        start
    };
    let mut rows = fetch(endpoint, query, recent, end, 201).await?;
    if recent > start && rows.len() < 201 {
        rows = fetch(endpoint, query, start, end, 201).await?;
    }
    if rows.len() < 201 {
        return Ok((rows, None));
    }
    let boundary =
        ns(&rows.last().expect("201 entries").timestamp).ok_or_else(http::failed)?;
    rows.retain(|r| ns(&r.timestamp).is_some_and(|t| t > boundary));
    let next = if rows.is_empty() {
        rows = fetch(endpoint, query, boundary, boundary + 1, 1001).await?;
        if rows.len() > 1000 {
            return Err(Error::precondition(
                "More than 1,000 log entries share a timestamp. Refine the log source.",
            ));
        }
        boundary
    } else {
        boundary + 1
    };
    let cursor = (next > start).then(|| Cursor {
        since: start.to_string(),
        before: next.to_string(),
    });
    Ok((rows, cursor))
}

#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "lowercase")]
enum Level {
    Fatal,
    Error,
    Warn,
    Info,
    Unknown,
}
#[derive(Deserialize, JsonSchema, Clone, Copy)]
#[serde(rename_all = "camelCase")]
enum Identifier {
    RequestId,
    JobId,
    RunId,
    Action,
    Outcome,
    Operation,
    Sqlstate,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Field {
    name: Identifier,
    value: String,
}
#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Input {
    #[serde(default)]
    hosts: Vec<String>,
    #[serde(default)]
    services: Vec<String>,
    #[serde(default)]
    levels: Vec<Level>,
    #[serde(default)]
    range: Period,
    #[serde(default)]
    search: String,
    field: Option<Field>,
    cursor: Option<Cursor>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
pub(in crate::ops) struct Entry {
    id: String,
    timestamp: String,
    message: String,
    level: String,
    host: String,
    service: String,
    fields: BTreeMap<String, String>,
}
#[derive(Serialize, Deserialize, JsonSchema)]
pub(in crate::ops) struct Source {
    host: String,
    service: String,
    lines: f64,
}

pub(super) fn schema(op: &str) -> Value {
    if op == "ops_logs_query" {
        json!(schema_for!(Input))
    } else {
        object(json!({}), &[])
    }
}
fn word(s: &str, max: usize, extra: &[u8]) -> bool {
    (1..=max).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}
fn host(s: &str) -> bool {
    word(s, 63, b"-")
}
fn service(s: &str) -> bool {
    word(s, 100, b"-_.")
}
/// An anchored alternation of names that passed `word`, as a LogQL string.
fn any(names: &[String]) -> Value {
    json!(
        names
            .iter()
            .map(|n| n.replace('.', "\\."))
            .collect::<Vec<_>>()
            .join("|")
    )
}
pub(super) fn search_query(labels: &[String], search: &str) -> String {
    let mut query = format!("{{{}}}", labels.join(","));
    if !search.is_empty() {
        query.push_str(&format!(" |= {}", json!(search)));
    }
    query
}
fn selector(input: &Input) -> Result<String, Error> {
    let bad = || Error::bad("Invalid log selection.");
    if input.hosts.len() > 20
        || input.services.len() > 50
        || !input.hosts.iter().all(|h| host(h))
        || !input.services.iter().all(|s| service(s))
        || input.search.encode_utf16().count() > 160
        || input
            .field
            .as_ref()
            .is_some_and(|f| !word(&f.value, 160, b"-_.:"))
    {
        return Err(bad());
    }
    let mut labels = vec![if input.hosts.is_empty() {
        r#"host=~".+""#.to_owned()
    } else {
        format!("host=~{}", any(&input.hosts))
    }];
    if !input.services.is_empty() {
        labels.push(format!("service=~{}", any(&input.services)));
    }
    if !input.levels.is_empty() {
        let levels = input
            .levels
            .iter()
            .map(|level| match level {
                Level::Fatal => "fatal",
                Level::Error => "error",
                Level::Warn => "warn",
                Level::Info => "info",
                Level::Unknown => "unknown",
            })
            .collect::<Vec<_>>();
        labels.push(format!("level=~{}", json!(levels.join("|"))));
    }
    let mut query = search_query(&labels, &input.search);
    if let Some(field) = &input.field {
        let name = match field.name {
            Identifier::RequestId => "request_id",
            Identifier::JobId => "job_id",
            Identifier::RunId => "run_id",
            Identifier::Action => "action",
            Identifier::Outcome => "outcome",
            Identifier::Operation => "operation",
            Identifier::Sqlstate => "sqlstate",
        };
        query.push_str(&format!(" | {name}={}", json!(field.value)));
    }
    Ok(query)
}

/// Check the configured reader without disclosing any labels or log contents.
pub(super) async fn check_connection(endpoint: &http::Endpoint) -> Result<bool, Error> {
    let end = Utc::now().timestamp_millis() * 1_000_000;
    let rows = fetch(endpoint, ALL_LOGS, end - 300_000_000_000, end, 1).await?;
    Ok(!rows.is_empty())
}

pub(super) async fn query(input: Value) -> Result<Value, Error> {
    let input: Input = serde_json::from_value(input)?;
    let query = selector(&input)?;
    let endpoint = http::Endpoint::optional("LOGS")?
        .ok_or_else(|| Error::precondition("Logs have not been configured."))?;
    let (rows, next_cursor) = page(&endpoint, &query, &input.range, input.cursor).await?;
    let entries = rows
        .into_iter()
        .map(|row| Entry {
            level: row.level().to_owned(),
            host: row.labels.get("host").cloned().unwrap_or_default(),
            service: row.labels.get("service").cloned().unwrap_or_default(),
            fields: FIELDS
                .iter()
                .filter_map(|f| Some(((*f).to_owned(), row.labels.get(*f)?.clone())))
                .collect(),
            id: row.id,
            timestamp: row.timestamp,
            message: row.message,
        })
        .collect();
    Ok(json!(super::responses::logs::Page {
        entries,
        next_cursor
    }))
}

/// Every host and service that sent a line in the last seven days, with its line count.
pub(super) async fn sources() -> Result<Value, Error> {
    let Some(endpoint) = http::Endpoint::optional("LOGS")? else {
        return Ok(json!(super::responses::logs::Sources {
            configured: false,
            sources: vec![]
        }));
    };
    let now = Utc::now().timestamp_millis() * 1_000_000;
    let query = r#"sum by (host, service) (count_over_time({host=~".+"}[7d]))"#;
    let data = ask(&endpoint, query, now, now, 1).await?;
    if data.result_type != "matrix" || data.result.len() > 2000 {
        return Err(http::failed());
    }
    let mut sources = data
        .result
        .into_iter()
        .filter_map(|mut series| {
            let (h, s) = (
                series.stream.remove("host")?,
                series.stream.remove("service")?,
            );
            let lines = series.values.last()?.get(1)?.as_str()?.parse().ok()?;
            (host(&h) && service(&s)).then_some(Source {
                host: h,
                service: s,
                lines,
            })
        })
        .collect::<Vec<_>>();
    sources.sort_by(|a, b| (&a.host, &a.service).cmp(&(&b.host, &b.service)));
    Ok(json!(super::responses::logs::Sources {
        configured: true,
        sources
    }))
}
