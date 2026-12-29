//! A bounded, read-only view of Monitor's minimized records. Never return a
//! raw journal line, even if an unrelated service writes to the same stream.
use super::{Error, Period, Row, SECOND, fetch, http, ns};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::net::IpAddr;

const MAX_REPORTS: usize = 100;
// Allow for 288 five-minute receiver updates and occasional restarts.
const MAX_LINES: usize = 410;

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Outcome {
    Allowed,
    Blocked,
    Unknown,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
enum Signal {
    Cins,
    Dshield,
    Zmap,
    Scan,
    Other,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "UPPERCASE")]
enum Protocol {
    Tcp,
    Udp,
    Icmp,
    #[serde(rename = "ICMPv6")]
    IcmpV6,
}

#[derive(Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
struct Threat {
    at: DateTime<Utc>,
    client: IpAddr,
    country: Option<String>,
    severity: u8,
    action: Outcome,
    signal: Signal,
    signature: Option<u32>,
    protocol: Option<Protocol>,
    port: Option<u16>,
    packets: Option<u32>,
    replies: Option<u32>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
enum Record {
    UnifiThreat(Threat),
    UnifiReceiver {
        #[serde(rename = "lastCef")]
        last_cef: Option<DateTime<Utc>>,
        incomplete: bool,
    },
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct Entry {
    id: String,
    event: Threat,
}

#[derive(Default, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub(in crate::ops) struct Report {
    receiver_at: Option<DateTime<Utc>>,
    last_cef: Option<DateTime<Utc>>,
    incomplete: bool,
    truncated: bool,
    entries: Vec<Entry>,
}

fn collect(rows: Vec<Row>, now: DateTime<Utc>) -> Report {
    let mut report = Report {
        truncated: rows.len() == MAX_LINES,
        ..Report::default()
    };
    // The query is newest first. A heartbeat proves that the receiver ran,
    // while last_cef is the last time it actually heard from the router.
    for row in rows {
        let Some(at) = ns(&row.timestamp).map(DateTime::from_timestamp_nanos) else {
            report.incomplete = true;
            continue;
        };
        match serde_json::from_str::<Record>(&row.message) {
            Ok(Record::UnifiReceiver {
                last_cef,
                incomplete,
            }) => {
                report.receiver_at.get_or_insert(at);
                report.incomplete |= incomplete;
                report.last_cef = report.last_cef.max(last_cef.filter(|t| {
                    *t <= at && (now - *t).num_seconds() < Period::Day.seconds()
                }));
            }
            Ok(Record::UnifiThreat(event))
                if event.severity <= 10
                    && (-60..=900).contains(&(at - event.at).num_seconds())
                    && event.country.as_ref().is_none_or(|code| {
                        code.len() == 2 && code.bytes().all(|n| n.is_ascii_uppercase())
                    }) =>
            {
                report.receiver_at.get_or_insert(at);
                report.last_cef.get_or_insert(at);
                if (now - event.at).num_seconds() >= Period::Day.seconds() {
                    continue;
                }
                if report.entries.len() == MAX_REPORTS {
                    report.truncated = true;
                } else {
                    report.entries.push(Entry { id: row.id, event });
                }
            }
            _ => report.incomplete = true,
        }
    }
    report
}

pub(in crate::ops) async fn read() -> Result<Value, Error> {
    let Some(endpoint) = http::Endpoint::optional("LOGS")? else {
        return Ok(json!(Report::default()));
    };
    let now = Utc::now();
    let end = now.timestamp_millis() * 1_000_000;
    let rows = fetch(
        &endpoint,
        r#"{host="monitor",service="homelab-unifi-threats"} |= `"kind":"unifi`"#,
        end - Period::Day.seconds() * SECOND,
        end,
        MAX_LINES,
    )
    .await?;
    Ok(json!(collect(rows, now)))
}
