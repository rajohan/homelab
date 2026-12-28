//! The status the dashboard shows and Mira reads. It says what Edge enforces right now
//! apart from what was asked for, and names a source it cannot see instead of counting
//! it as zero.
use super::{
    AGENT_QUIET, Site, control,
    detect::SCENARIOS,
    state::{self, Mode, State},
};
use chrono::{DateTime, DurationRound, TimeDelta, Utc};
use serde_json::{Value, json};

fn coverage(state: &State, now: DateTime<Utc>) -> Value {
    let reading = state
        .traffic
        .read_at
        .is_some_and(|at| now - at <= AGENT_QUIET);
    let detecting = state
        .detector
        .read_at
        .is_some_and(|at| now - at <= AGENT_QUIET);
    json!([
        {
            "source": "Public app requests on Edge",
            "available": reading,
            "lastAt": state.traffic.last_event_at,
            "detail": "Client, status, name, route, size and duration of each request Traefik logs for the public apps. No path, query, header, cookie or content is logged.",
        },
        {
            "source": "CrowdSec detections",
            "available": detecting,
            "lastAt": state.detector.read_at,
            "detail": "Bursts of sign-in redirects, refusals and missing pages from one client on one name. A cancelled request, playback and a single refusal never count.",
        },
        {
            "source": "Rate-limited requests",
            "available": false,
            "lastAt": null,
            "detail": "Traefik leaves responses with status 429 out of its access log.",
        },
        {
            "source": "Auth, dashboard and private routes",
            "available": false,
            "lastAt": null,
            "detail": "These routes are not logged, and no block can name them.",
        },
        {
            "source": "Request paths, headers and content",
            "available": false,
            "lastAt": null,
            "detail": "Not logged, so no detection can depend on them.",
        },
        {
            "source": "SSH, DNS and the firewall",
            "available": false,
            "lastAt": null,
            "detail": "Not read by this feature and never blocked by it.",
        },
        {
            "source": "CrowdSec community lists and Console",
            "available": false,
            "lastAt": null,
            "detail": "Not used. Edge is not registered with CrowdSec and shares no event, address or log.",
        },
    ])
}

pub(super) fn build(site: &Site, state: &State, now: DateTime<Utc>) -> Value {
    let enforcing = site.block.exists();
    // What Traefik can refuse right now. A route file without a record still refuses
    // until the guard removes it, and so does a removed file Traefik has not let go of.
    let actual = match (enforcing, state.mode) {
        // A file removed a moment ago, before the record followed it.
        (false, mode) if state.enforcement.is_some() && mode != Mode::Observe => mode,
        (false, _) if state.enforcement.is_some() || !state.lingering.is_empty() => {
            Mode::Block
        }
        (false, _) => Mode::Observe,
        (true, Mode::Observe) => Mode::Block,
        (true, mode) => mode,
    };
    let hours = state
        .traffic
        .hours
        .iter()
        .map(|hour| {
            let detections = state
                .detections
                .iter()
                .filter(|row| {
                    row.at.duration_trunc(TimeDelta::hours(1)).ok() == Some(hour.hour)
                })
                .count();
            json!({
                "hour": hour.hour,
                "requests": hour.requests,
                "rejected": hour.rejected,
                "unattributed": hour.unattributed,
                "detections": detections,
            })
        })
        .collect::<Vec<_>>();
    let routes = state
        .traffic
        .routes
        .iter()
        .map(|(name, route)| json!({"name": name, "requests": route.requests, "lastAt": route.last_at}))
        .collect::<Vec<_>>();
    let terms = state.enforcement.as_ref().map(|terms| {
        json!({
            "hosts": terms.hosts,
            "scenarios": terms.scenarios,
            "banMinutes": terms.ban_seconds / 60,
            "since": terms.since,
            "deadline": terms.deadline,
            "verifiedAt": terms.verified_at,
            "served": terms.served,
            "actor": terms.actor,
        })
    });
    let scenarios = SCENARIOS
        .iter()
        .map(|(name, label, description)| json!({"name": name, "label": label, "description": description}))
        .collect::<Vec<_>>();
    let missing = control::blockers(site, state, now);
    json!({
        "checkedAt": now,
        "revision": state.revision,
        "actual": actual,
        "requested": state.requested,
        "returned": state.returned,
        "emergencyStop": site.stopped(),
        "terms": terms,
        "eligibleHosts": site.hosts,
        "scenarios": scenarios,
        "limits": {
            "blocks": state::BLOCKS,
            "banMinutes": [5, 60],
            "exemptMinutes": [5, 1440],
            "trialMinutes": super::TRIAL.num_minutes(),
        },
        "health": {
            "guardAt": site.beaten("guard"),
            "agentAt": site.beaten("agent"),
            "detectorAt": state.detector.read_at,
            "detectorFailedAt": state.detector.failed_at,
            "ignoredRecords": state.detector.ignored,
            "addressesAt": state.own.learned_at,
            // While a change waits for Traefik, the file it replaces is on record
            // too. That is not a route left behind.
            "lingeringSince": state
                .lingering
                .first()
                .filter(|_| state.enforcement.is_none())
                .map(|row| row.since),
            "missing": missing,
        },
        "coverage": coverage(state, now),
        "traffic": {
            "readAt": state.traffic.read_at,
            "failedAt": state.traffic.failed_at,
            "lastEventAt": state.traffic.last_event_at,
            "gapAt": state.traffic.gap_at,
            "hours": hours,
            "routes": routes,
        },
        "detections": state.detections,
        "blocks": state.blocks,
        "exemptions": state.exemptions,
        "history": state.history,
    })
}
