//! What CrowdSec detected. CrowdSec only detects: its decisions are never read, so a
//! manual, imported or leftover decision cannot reach the route file. Only an alert that
//! one of Edge's own detections raised counts.
//!
//! Local detections count by a network of exactly one client's size: an IPv4 address
//! with `/32`, or the `/64` an IPv6 address is in. That is what an alert names. A block
//! names one address, so each alert is read with the events CrowdSec keeps of it, which
//! say how many each address of that network sent.
use super::{Checked, Site, address, rule, state::Detector};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::{cmp::Reverse, collections::BTreeMap, net::IpAddr, time::Duration};

/// Sign-ins that Auth refused, with the limit that blocks. It is the one detection a
/// block is made for: Auth answers a sign-in with 401 only to a request from its own
/// pages, so a page elsewhere cannot have a visitor's browser fill this bucket.
pub(super) const SIGNINS: &str = "homelab/auth-refused-signins";
/// The same sign-ins with a lower limit. It reports, and no block is ever made for it.
pub(super) const ATTEMPTS: &str = "homelab/auth-signin-attempts";
/// The unmodified Hub rule counts fast failures at Auth by IP. Report only.
pub(super) const HUB: &str = "crowdsecurity/http-generic-bf";

/// The detections Edge ships, with their names for an operator. Three read the sign-ins
/// Auth itself refused. Two read the fields Traefik's access log keeps, where a status
/// alone says little: each needs a burst from one client on one name, and a redirect, a
/// cancelled request, playback and a single refusal never count. Those two only report.
/// Any page can make a visitor's browser ask a public name for addresses that answer
/// 401, 403 or 404, so such a burst does not show who meant it.
pub(super) const SCENARIOS: [(&str, &str, &str); 5] = [
    (
        SIGNINS,
        "Sign-in burst",
        "More than 12 sign-ins refused for one client, faster than one in 30 seconds.",
    ),
    (
        ATTEMPTS,
        "Failed sign-ins",
        "More than 5 sign-ins refused for one client, faster than one a minute. Reported only: it never blocks.",
    ),
    (
        HUB,
        "Rapid sign-in failures",
        "CrowdSec Hub detected more than 5 refused sign-ins from one IP, faster than one every 10 seconds. Report only.",
    ),
    (
        "homelab/edge-denied-burst",
        "Access denied",
        "More than 20 answers of 401 or 403 to one client on one name, faster than one in 20 seconds. Reported only: it never blocks.",
    ),
    (
        "homelab/edge-missing-burst",
        "Missing pages",
        "More than 40 missing pages for one client on one name, faster than one in 10 seconds. Reported only: it never blocks.",
    ),
];

/// Whether a detection only reports. No block is made for it in any mode. That is
/// every detection but the one of sign-ins past the higher limit, whose client is kept
/// from the names an operator selected and never from Auth.
pub(super) fn reports(scenario: &str) -> bool {
    scenario != SIGNINS
}

#[derive(Deserialize)]
struct Alert {
    id: u64,
    kind: Option<String>,
    scenario: Option<String>,
    created_at: Option<String>,
    events_count: Option<u64>,
    source: Option<Source>,
    events: Option<Vec<Event>>,
}

#[derive(Deserialize)]
struct Source {
    scope: Option<String>,
    value: Option<String>,
}

#[derive(Deserialize)]
struct Event {
    meta: Option<Vec<Meta>>,
}

#[derive(Deserialize)]
struct Meta {
    key: String,
    value: String,
}

pub(super) struct Seen {
    pub alert: u64,
    pub at: DateTime<Utc>,
    pub scenario: String,
    /// What CrowdSec counted the events by, as the alert names it.
    pub counted: String,
    pub events: u64,
    pub host: String,
    /// How many events CrowdSec keeps of the alert: the whole burst that filled the
    /// bucket.
    pub kept: u64,
    /// The addresses those events came from and how many each sent, the busiest first.
    pub senders: Vec<(IpAddr, u64)>,
}

pub(super) struct Reading {
    /// Oldest first.
    pub seen: Vec<Seen>,
    /// Records newer than the cursor that are not Edge detections.
    pub ignored: u64,
    pub newest: u64,
    /// When CrowdSec made the alert with that number, as far as this reading says.
    pub newest_at: Option<DateTime<Utc>>,
    /// CrowdSec's alert numbers started over, so the cursor was set anew.
    pub restarted: bool,
}

/// Alerts newer than `cursor`. CrowdSec keeps a week of alerts; a day is far more than
/// the time between two runs, and an alert older than the cursor is never returned.
/// Ask for local scenario alerts of either scope in one reading. List imports can be
/// arbitrarily large and never count. Filtering by decision origin would also lose
/// real alerts because Edge deliberately creates no CrowdSec decisions.
pub(super) async fn read(site: &Site, known: &Detector) -> Checked<Reading> {
    const FAILED: &str = "security_detection_unavailable";
    let (cursor, last) = (known.cursor, known.read_at);
    let (done, text) = site
        .cscli(
            &[
                "alerts", "list", "--output", "json", "--since", "24h", "--limit", "300",
                "--kind", "crowdsec",
            ],
            Duration::from_secs(20),
        )
        .await?;
    if !done {
        return Err(FAILED);
    }
    let alerts = serde_json::from_str::<Option<Vec<Alert>>>(&text)
        .map_err(|_| FAILED)?
        .unwrap_or_default();
    // CrowdSec numbers its alerts upwards. An alert made after the last reading while
    // no number is above the cursor, or while the cursor's own number names an alert
    // made at another time, means the numbers started over, as they do when
    // CrowdSec's database is replaced. Then the time says what is new: what was made
    // after the last reading is, and everything else was handled before or is history.
    // CrowdSec keeps whole seconds, so the second of the last reading counts as after.
    let recent = |alert: &Alert| {
        made(alert)
            .zip(last)
            .is_some_and(|(made, last)| made + TimeDelta::seconds(1) > last)
    };
    let newest = alerts.iter().map(|alert| alert.id).max();
    let another = known.cursor_at.is_some_and(|at| {
        alerts
            .iter()
            .any(|alert| alert.id == cursor && made(alert).is_some_and(|made| made != at))
    });
    let restarted = (another || newest.is_some_and(|newest| newest < cursor))
        && alerts.iter().any(recent);
    let top = match newest {
        Some(newest) if restarted => newest,
        Some(newest) => newest.max(cursor),
        None => cursor,
    };
    let mut reading = Reading {
        seen: Vec::new(),
        ignored: 0,
        newest: top,
        newest_at: alerts
            .iter()
            .find(|alert| alert.id == top)
            .and_then(made)
            .or(known.cursor_at.filter(|_| top == cursor && !restarted)),
        restarted,
    };
    for alert in alerts {
        if if restarted {
            !recent(&alert)
        } else {
            alert.id <= cursor
        } {
            continue;
        }
        match detection(alert) {
            Some(seen) => reading.seen.push(seen),
            None => reading.ignored += 1,
        }
    }
    reading.seen.sort_unstable_by_key(|seen| seen.alert);
    Ok(reading)
}

/// When CrowdSec made the alert.
fn made(alert: &Alert) -> Option<DateTime<Utc>> {
    let made = DateTime::parse_from_rfc3339(alert.created_at.as_deref()?);
    Some(made.ok()?.to_utc())
}

fn detection(alert: Alert) -> Option<Seen> {
    let at = made(&alert)?;
    let scenario = alert.scenario?;
    let source = alert.source?;
    let hub = scenario == HUB;
    if alert.kind.as_deref() != Some("crowdsec")
        || source.scope.as_deref() != Some(if hub { "Ip" } else { "Range" })
        || !SCENARIOS.iter().any(|(name, ..)| *name == scenario)
    {
        return None;
    }
    // Every event of one alert is for one name: the detections group by client and
    // name, and a refused sign-in is always for Auth's.
    let mut host = None;
    let mut senders = BTreeMap::<IpAddr, u64>::new();
    let events = alert.events.unwrap_or_default();
    for meta in events.iter().flat_map(|event| event.meta.iter().flatten()) {
        match meta.key.as_str() {
            "target_fqdn" if host.is_none() => host = Some(rule::name(&meta.value)),
            // The address as the log wrote it, which need not be its shortest form.
            "source_ip" => {
                if let Some(sender) = address::single(&meta.value) {
                    *senders.entry(sender).or_default() += 1;
                }
            }
            _ => {}
        }
    }
    let mut counted = source.value?;
    if hub {
        // The Hub rule counts a single address. Match it to the same client's local
        // bucket for deduplication, while retaining exactly who sent the requests.
        let sender = address::single(&counted)?;
        if senders.len() != 1 || !senders.contains_key(&sender) {
            return None;
        }
        counted = match sender {
            IpAddr::V4(ip) => ip.to_string(),
            IpAddr::V6(ip) => address::Net::around(ip, 64).sixty_four()?,
        };
    }
    let mut senders = senders.into_iter().collect::<Vec<_>>();
    senders.sort_unstable_by_key(|(sender, sent)| (Reverse(*sent), *sender));
    Some(Seen {
        alert: alert.id,
        at,
        scenario,
        counted,
        events: alert.events_count.unwrap_or_default(),
        host: host.unwrap_or_default(),
        kept: events.len() as u64,
        senders,
    })
}
