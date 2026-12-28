//! What CrowdSec detected. CrowdSec only detects: its decisions are never read, so a
//! manual, imported or leftover decision cannot reach the route file. Only an alert that
//! one of Edge's own detections raised for one client counts.
use super::{Checked, Site, rule};
use crate::command;
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::time::Duration;

/// The detections Edge ships for the fields its access log keeps, with their names for
/// an operator. A status alone says little, so each one needs a burst from one client on
/// one name; a cancelled request, playback and a single refusal never count.
pub(super) const SCENARIOS: [(&str, &str, &str); 3] = [
    (
        "homelab/edge-signin-flood",
        "Repeated sign-in redirects",
        "One client was sent to sign-in more than 100 times faster than one request a second.",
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
    /// CrowdSec's alert numbers started over, so the cursor was set anew.
    pub restarted: bool,
}

/// Alerts newer than `cursor`. CrowdSec keeps a week of alerts; a day is far more than
/// the time between two runs, and an alert older than the cursor is never returned.
/// Only alerts about one address are asked for: a list somebody imported is one alert of
/// any size, and it could never be a detection. `last` is when alerts were last read.
pub(super) async fn read(
    site: &Site,
    cursor: u64,
    last: Option<DateTime<Utc>>,
) -> Checked<Reading> {
    const FAILED: &str = "security_detection_unavailable";
    let (program, fixed) = site.cscli.split_first().ok_or(FAILED)?;
    let arguments = fixed.iter().map(String::as_str).chain([
        "alerts", "list", "--output", "json", "--since", "24h", "--limit", "300",
        "--scope", "ip",
    ]);
    #[cfg_attr(target_os = "linux", expect(unused_mut))]
    let mut cscli =
        command::prepared(program, arguments, false, None).map_err(|_| FAILED)?;
    #[cfg(not(target_os = "linux"))]
    site.workstation(&mut cscli);
    let (status, text, _) =
        command::capture_command(cscli, None, Duration::from_secs(20))
            .await
            .map_err(|_| FAILED)?;
    if !status.success() {
        return Err(FAILED);
    }
    let alerts = serde_json::from_str::<Option<Vec<Alert>>>(&text)
        .map_err(|_| FAILED)?
        .unwrap_or_default();
    // CrowdSec numbers its alerts upwards. An alert made after the last reading with
    // a number below the cursor means the numbers started over, as they do when
    // CrowdSec's database is replaced. Then the time says what is new: what was made
    // after the last reading is, and everything else was handled before or is history.
    // CrowdSec keeps whole seconds, so the second of the last reading counts as after.
    let recent = |alert: &Alert| {
        made(alert)
            .zip(last)
            .is_some_and(|(made, last)| made + TimeDelta::seconds(1) > last)
    };
    let newest = alerts.iter().map(|alert| alert.id).max();
    let restarted =
        newest.is_some_and(|newest| newest < cursor) && alerts.iter().any(recent);
    let mut reading = Reading {
        seen: Vec::new(),
        ignored: 0,
        newest: newest.filter(|_| restarted).unwrap_or(cursor),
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
        reading.newest = reading.newest.max(alert.id);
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
    // Every event of one alert is for one name: the detections group by client and name.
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
