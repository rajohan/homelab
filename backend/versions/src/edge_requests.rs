//! The entire read-only protocol between Dashboard, its worker and Edge.
//! No log path, SSH target or raw log line is part of it.
use chrono::{DateTime, TimeDelta, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

pub const PAGE: usize = 50;
pub const INPUT_BYTES: u64 = 1024;
pub const OUTPUT_BYTES: u64 = 64 * 1024;
pub const ID_LENGTH: usize = 48;

fn cursor(id: &str) -> bool {
    id.len() == ID_LENGTH
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Query {
    pub hour: DateTime<Utc>,
    #[serde(default)]
    pub refused: bool,
    pub before: Option<String>,
    pub search: Option<String>,
}

impl Query {
    /// Only an exact chart hour, including the current one, may be read.
    pub fn valid(&self, now: DateTime<Utc>) -> bool {
        self.hour.timestamp() % 3600 == 0
            && self.hour.timestamp_subsec_nanos() == 0
            && self.hour <= now
            && now - self.hour < TimeDelta::hours(24)
            && self.before.as_deref().is_none_or(cursor)
            && self.search.as_ref().is_none_or(|text| {
                text.len() <= 64
                    && text.bytes().all(|b| b.is_ascii_graphic() || b == b' ')
            })
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "UPPERCASE")]
pub enum Method {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
    Options,
    Trace,
    Connect,
    #[serde(other)]
    Other,
}

#[derive(Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Refusal {
    Local,
    List,
}

/// Ordered by start time and a stable tie breaker in `id`.
#[derive(Serialize, Deserialize, JsonSchema, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Entry {
    pub id: String,
    pub at: DateTime<Utc>,
    pub client: Option<IpAddr>,
    pub local: bool,
    pub country: Option<String>,
    pub host: Option<String>,
    pub method: Method,
    pub status: u16,
    pub duration_us: Option<u64>,
    pub bytes: Option<u64>,
    pub refused: Option<Refusal>,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Page {
    pub hour: DateTime<Utc>,
    pub entries: Vec<Entry>,
    pub next: Option<String>,
    pub incomplete: bool,
}

impl Page {
    /// Enforce the time window, descending order and advancing cursor before
    /// forwarding a host reply. Never forward a host-supplied country label.
    pub fn matches(&self, query: &Query) -> bool {
        if self.hour != query.hour || self.entries.len() > PAGE {
            return false;
        }
        let mut previous = query.before.as_deref();
        for row in &self.entries {
            if !cursor(&row.id)
                || previous.is_some_and(|id| row.id.as_str() >= id)
                || row.at < self.hour
                || row.at - self.hour >= TimeDelta::hours(1)
                || !(100..600).contains(&row.status)
                || row.status == 429
                || (query.refused && row.refused.is_none())
                || row.client.is_some_and(|ip| ip.is_loopback())
                || row.host.as_ref().is_some_and(|host| {
                    host.is_empty()
                        || host.len() > 253
                        || !host.bytes().all(|b| {
                            b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.')
                        })
                })
            {
                return false;
            }
            previous = Some(&row.id);
        }
        self.next.is_none()
            || (self.entries.len() == PAGE && self.next.as_deref() == previous)
    }
}
