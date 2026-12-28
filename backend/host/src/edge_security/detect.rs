//! What CrowdSec detected. CrowdSec only detects: its decisions are never read, so a
//! manual, imported or leftover decision cannot reach the route file. Only an alert that
//! one of Edge's own detections raised for one client counts.
use super::{Checked, Site, rule, state::Detector};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::time::Duration;

/// Sign-ins that Auth refused. It is the one detection that is not about a public name.
const SIGNINS: &str = "homelab/auth-refused-signins";

/// The detections Edge ships, with their names for an operator. Two read the fields
/// Traefik's access log keeps, where a status alone says little: each needs a burst from
/// one client on one name, and a redirect, a cancelled request, playback and a single
/// refusal never count. One reads the sign-ins Auth itself refused.
pub(super) const SCENARIOS: [(&str, &str, &str); 3] = [
    (
        SIGNINS,
        "Repeated refused sign-ins",
        "Auth refused more than 12 sign-ins from one client faster than one in 30 seconds.",
    ),
    (
        "homelab/edge-denied-burst",
        "Repeated refused requests",
        "One client was refused with 401 or 403 more than 20 times faster than one request in 20 seconds.",
    ),
    (
        "homelab/edge-missing-burst",
        "Repeated requests for missing pages",
        "One client asked for missing pages more than 40 times faster than one request in 10 seconds.",
    ),
];

/// Whether a detection is about a client and not about one public name. Its client is
/// kept from the names an operator selected. Auth itself is never blocked.
pub(super) fn anywhere(scenario: &str) -> bool {
    scenario == SIGNINS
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
    pub client: String,
    pub events: u64,
    pub host: String,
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
/// Only alerts about one address are asked for: a list somebody imported is one alert of
/// any size, and it could never be a detection. `known` is what the last reading left.
pub(super) async fn read(site: &Site, known: &Detector) -> Checked<Reading> {
    const FAILED: &str = "security_detection_unavailable";
    let (cursor, last) = (known.cursor, known.read_at);
    let (done, text) = site
        .cscli(
            &[
                "alerts", "list", "--output", "json", "--since", "24h", "--limit", "300",
                "--scope", "ip",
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
    if alert.kind.as_deref() != Some("crowdsec")
        || source.scope.as_deref() != Some("Ip")
        || !SCENARIOS.iter().any(|(name, ..)| *name == scenario)
    {
        return None;
    }
    // Every event of one alert is for one name: the detections group by client and
    // name, and a refused sign-in is always for Auth's.
    let host = alert
        .events
        .iter()
        .flatten()
        .flat_map(|event| event.meta.iter().flatten())
        .find(|meta| meta.key == "target_fqdn")
        .map(|meta| rule::name(&meta.value))
        .unwrap_or_default();
    Some(Seen {
        alert: alert.id,
        at,
        scenario,
        client: source.value?,
        events: alert.events_count.unwrap_or_default(),
        host,
    })
}
