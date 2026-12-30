//! The status the dashboard shows and Mira reads. It says what Edge enforces right now
//! apart from what an operator wants, and names a source it cannot see instead of
//! counting it as zero.
use super::{
    AGENT_QUIET, Site, control,
    detect::{self, SCENARIOS},
    lists::{self, Lists},
    rule, setup,
    state::{self, Mode, State},
};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

fn coverage(site: &Site, state: &State, lists: &Lists, now: DateTime<Utc>) -> Value {
    let reading = state
        .traffic
        .read_at
        .is_some_and(|at| now - at <= AGENT_QUIET);
    let detecting = state
        .detector
        .read_at
        .is_some_and(|at| now - at <= AGENT_QUIET);
    let signins = state.traffic.routes.get(rule::SIGNIN_ROUTER);
    let registered = site.registered();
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
            "detail": "Bursts of refusals and missing pages from one client on one name, and of sign-ins Auth refused. A redirect, a cancelled request, playback and a single refusal never count. An IPv6 client is counted by its /64, and a block names one address.",
        },
        {
            "source": "Sign-ins refused by Auth",
            "available": reading && detecting && site.signins(),
            "lastAt": signins.map(|route| route.last_at),
            "detail": "Auth's answer to each sign-in: client and status, no username, password, token or path. Auth stops one account after 10 attempts in five minutes with status 429, which is not logged. So guessing at one account is reported, and a client that tries several accounts can be blocked. Refusals slower than one a minute are left to Auth's limits.",
        },
        {
            "source": "CrowdSec community list and subscribed lists",
            "available": registered
                && lists.read_at.is_some_and(|at| now - at <= lists::EVERY * 3),
            "lastAt": lists.read_at,
            "detail": if registered {
                "Addresses CrowdSec receives from its Central API. Edge shares no event, address or log in return."
            } else {
                "Not used. Edge is not registered with CrowdSec, contacts nothing outside itself for this feature and shares no event, address or log."
            },
        },
        {
            "source": "Rate-limited requests",
            "available": false,
            "lastAt": null,
            "detail": "Traefik leaves responses with status 429 out of its access log.",
        },
        {
            "source": "Other requests to Auth, the dashboard and private routes",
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
    ])
}

/// The connection to CrowdSec's Central API, the lists it brought and what of them
/// Edge refuses. A list the operator has not confirmed is counted and never refused.
fn central(site: &Site, state: &State, lists: &Lists, now: DateTime<Utc>) -> Value {
    let terms = state.enforcement.as_ref();
    // In Observe the numbers say what confirming every list would refuse.
    let selected = match terms {
        Some(terms) => terms.lists.clone(),
        None => lists
            .sources
            .iter()
            .map(|source| source.key.clone())
            .collect(),
    };
    let wanted = site
        .shields(&state.own, now)
        .ok()
        .map(|shields| lists.wanted(&selected, &shields, state, now));
    let sources = lists
        .sources
        .iter()
        .enumerate()
        .map(|(at, source)| {
            // Only lists in the calculation have counts. The zeroes in other
            // slots are placeholders, not evidence that no address qualifies.
            let tally = wanted
                .as_ref()
                .filter(|_| selected.contains(&source.key))
                .and_then(|wanted| wanted.tally.get(at));
            json!({
                "key": source.key,
                "name": source.name,
                "addresses": source.addresses,
                "ranges": source.ranges,
                "other": source.other,
                "updatedAt": source.updated_at,
                "until": source.until,
                "confirmed": terms.is_some_and(|terms| terms.lists.contains(&source.key)),
                "eligible": tally.map(|tally| tally[0]),
                "protected": tally.map(|tally| tally[1]),
                "over": tally.map(|tally| tally[2]),
            })
        })
        .collect::<Vec<_>>();
    json!({
        "registered": site.registered(),
        "connected": state.central.connected,
        "checkedAt": state.central.checked_at,
        "reached": state.central.reached,
        "reachedAt": state.central.reached_at,
        "enrolled": state.central.enrolled,
        "plan": state.central.plan,
        "retriedAt": state.central.tried_at,
        "restarts": state.central.restarts,
        "sharingOff": site.unshared(),
        "readAt": lists.read_at,
        "failedAt": lists.failed_at,
        "foreign": lists.foreign,
        "limit": lists::LIMIT,
        "enforced": terms.map_or(0, |terms| terms.listed),
        "publishedAt": terms.and_then(|terms| terms.listed_at),
        "sources": sources,
    })
}

pub(super) async fn build(site: &Site, state: &State, now: DateTime<Utc>) -> Value {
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
    // A block refuses only while a route can. The ones Edge keeps in Observe, to bring
    // them back with the confirmed terms, are reported apart from those.
    let none = Vec::new();
    let (blocks, kept) = if actual == Mode::Observe {
        (&none, &state.blocks)
    } else {
        (&state.blocks, &none)
    };
    let mut lists = site.lists();
    lists.expire(now);
    let hours = state
        .traffic
        .hours
        .iter()
        .map(|hour| {
            json!({
                "hour": hour.hour,
                "requests": hour.requests,
                "rejected": hour.rejected,
                "listed": hour.listed,
                "matched": hour.matched,
                "unattributed": hour.unattributed,
                "detections": hour.detections,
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
        // Every selected name, also one nobody asked for.
        let tried = terms
            .hosts
            .iter()
            .map(|host| {
                let tried = terms.tried.get(host).cloned().unwrap_or_default();
                json!({
                    "host": host,
                    "answered": tried.answered,
                    "redirected": tried.redirected,
                    "inside": tried.inside,
                    "lastOutsideAt": tried.last_outside_at,
                })
            })
            .collect::<Vec<_>>();
        json!({
            "hosts": terms.hosts,
            "scenarios": terms.scenarios,
            "lists": terms.lists,
            "banMinutes": terms.ban_seconds / 60,
            "since": terms.since,
            "deadline": terms.deadline,
            "routeConfirmedAt": terms.verified_at,
            "tried": tried,
            "actor": terms.actor,
        })
    });
    let policy = state.policy.as_ref().map(|policy| {
        json!({
            "hosts": policy.hosts,
            "scenarios": policy.scenarios,
            "lists": policy.lists,
            "banMinutes": policy.ban_seconds / 60,
            "confirmedAt": policy.confirmed_at,
            "actor": policy.actor,
        })
    });
    let scenarios = SCENARIOS
        .iter()
        .map(|(name, label, description)| {
            json!({
                "name": name,
                "label": label,
                "description": description,
                "blocks": !detect::reports(name),
            })
        })
        .collect::<Vec<_>>();
    let missing = control::blockers(site, state, now);
    // An operator confirmed Block and Edge is in Observe. Either Edge brings blocking
    // back by itself once the checks pass, or only the operator can.
    let wanted = state
        .requested
        .as_ref()
        .is_some_and(|asked| asked.mode != Mode::Observe);
    let divergence = state
        .returned
        .as_ref()
        .filter(|returned| wanted && actual == Mode::Observe && returned.confirmed)
        .map(|returned| {
            let resumes = returned.resumes && state.policy.is_some();
            json!({
                "since": returned.at,
                "reason": returned.reason,
                "resumes": resumes,
                "waiting": if resumes { missing.clone() } else { Vec::new() },
                "action": if resumes { "wait" } else { "activate" },
            })
        });
    let steps = setup::steps(site, now).await;
    json!({
        "checkedAt": now,
        "requestLog": true,
        "installation": state.installation,
        "revision": state.revision,
        "actual": actual,
        "requested": state.requested,
        "returned": state.returned,
        "divergence": divergence,
        "emergencyStop": site.stopped(),
        // Which stop it is. An operator acknowledges this one and no later one.
        "emergencyStopAt": site.stop_set(),
        "terms": terms,
        "administration": state.administration.as_ref().map(|asked| {
            json!({"checkedAt": asked.at, "failure": asked.failure})
        }),
        "policy": policy,
        "eligibleHosts": site.hosts,
        "scenarios": scenarios,
        "limits": {
            "blocks": state::BLOCKS,
            "exemptions": state::EXEMPTIONS,
            "listed": lists::LIMIT,
            "banMinutes": [5, 60],
            "exemptMinutes": [5, 1440],
            "trialMinutes": super::TRIAL.num_minutes(),
        },
        "setup": {
            "complete": steps.iter().all(|step| step["done"] == true),
            "steps": steps,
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
        "coverage": coverage(site, state, &lists, now),
        "central": central(site, state, &lists, now),
        "traffic": {
            "readAt": state.traffic.read_at,
            "failedAt": state.traffic.failed_at,
            "lastEventAt": state.traffic.last_event_at,
            "gapAt": state.traffic.gap_at,
            "hours": hours,
            "routes": routes,
        },
        "detections": state.detections,
        "blocks": blocks,
        "keptBlocks": kept,
        "hits": state.hits,
        "exemptions": state.exemptions,
        "history": state.history,
    })
}
