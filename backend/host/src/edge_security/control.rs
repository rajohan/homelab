//! What an operator may change. The dashboard sends these after it has checked a fresh
//! second factor; nothing an alert, a log line or a timer says can reach this code.
//! Every change is measured in Traefik before it is reported, and a change that cannot
//! be measured ends in Observe.
use super::{
    AGENT_QUIET, Checked, Site, TRIAL, address,
    detect::SCENARIOS,
    engine::{let_go, publish, release, settle},
    probe, random, report, rule,
    state::{self, Enforcement, Exemption, Mode, Requested, State},
    traffic,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{fs, time::Duration};

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Action {
    /// Start a trial of Block on the given names.
    Activate,
    /// Keep Block after the trial was checked.
    Confirm,
    /// Return to Observe.
    Observe,
    /// Lift the block on one address, with an optional exemption.
    Unblock,
    Unexempt,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    action: Action,
    /// Who asked, as the dashboard verified them.
    actor: String,
    reason: String,
    /// The mode revision the operator reviewed.
    revision: Option<u64>,
    #[serde(default)]
    hosts: Vec<String>,
    ban_minutes: Option<i64>,
    /// The operator saw that the emergency stop is set and turns blocking on anyway.
    #[serde(default)]
    emergency_acknowledged: bool,
    client: Option<String>,
    exempt_minutes: Option<i64>,
}

fn plain(text: &str, limit: usize) -> bool {
    !text.trim().is_empty()
        && text.chars().count() <= limit
        && !text.chars().any(char::is_control)
}

/// What must hold before blocking can start, apart from what only Traefik can answer.
/// The dashboard shows the same list, so an operator sees what is missing beforehand.
pub(super) fn blockers(
    site: &Site,
    state: &State,
    now: DateTime<Utc>,
) -> Vec<&'static str> {
    let recent = |at: Option<DateTime<Utc>>, limit: TimeDelta| {
        at.is_some_and(|at| now - at <= limit)
    };
    let mut missing = Vec::new();
    // The independent return must be running before there is anything to return from.
    if !recent(site.beaten("guard"), TimeDelta::seconds(60)) {
        missing.push("security_guard_missing");
    }
    if !recent(state.detector.read_at, AGENT_QUIET) {
        missing.push("security_detection_unavailable");
    }
    if !recent(state.traffic.read_at, AGENT_QUIET) {
        missing.push("security_coverage_missing");
    }
    if site.shields(&state.own, now).is_err() {
        missing.push("security_addresses_unknown");
    }
    if site.boot().is_err() {
        missing.push("security_boot_unknown");
    }
    missing
}

fn reviewed(state: &State, request: &Request) -> Checked<()> {
    if request.revision == Some(state.revision) {
        Ok(())
    } else {
        Err("security_state_changed")
    }
}

async fn activate(
    site: &Site,
    state: &mut State,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    if state.mode != Mode::Observe {
        return Err("security_already_enforcing");
    }
    reviewed(state, request)?;
    // The stop the operator was shown. One set after this moment is another stop.
    let shown = site.stop_set();
    if shown.is_some() && !request.emergency_acknowledged {
        return Err("security_emergency_stop");
    }
    let mut hosts = request.hosts.clone();
    hosts.sort_unstable();
    hosts.dedup();
    if hosts.is_empty()
        || !hosts
            .iter()
            .all(|name| rule::host(name) && site.hosts.contains(name))
    {
        return Err("security_scope_invalid");
    }
    let ban = request
        .ban_minutes
        .filter(|minutes| (5..=60).contains(minutes))
        .ok_or("security_duration_invalid")?;
    if let Some(code) = blockers(site, state, now).first() {
        return Err(*code);
    }
    // Traefik must be serving, must have let go of every earlier route file, and must
    // not refuse anything yet.
    settle(site, state, now).await;
    let before = let_go(site, state).await?;
    if !state.lingering.is_empty() || !before.open || !before.answered {
        return Err("security_edge_unreachable");
    }
    if !probe::administration(site, &random()?).await {
        return Err("security_administration_unverified");
    }
    let boot = site.boot()?;
    let deadline = now + TRIAL;
    state.mode = Mode::Trial;
    state.revision += 1;
    state.returned = None;
    state.requested = Some(Requested {
        mode: Mode::Block,
        at: now,
        actor: request.actor.clone(),
    });
    state.enforcement = Some(Enforcement {
        hosts: hosts.clone(),
        scenarios: SCENARIOS
            .iter()
            .map(|(name, ..)| (*name).to_owned())
            .collect(),
        ban_seconds: ban * 60,
        since: now,
        deadline: Some(deadline),
        boot,
        nonce: String::new(),
        published: Vec::new(),
        verified_at: None,
        served: 0,
        actor: request.actor.clone(),
    });
    // Only an activation Traefik confirmed lifts the emergency stop, and only the stop
    // the operator was shown. One set since then stays and ends the activation.
    let again = (
        "The emergency stop was set during the activation.",
        "security_emergency_stop",
    );
    let failed = if !publish(site, state, now, shown.as_deref()).await {
        Some(if site.stop_set() == shown {
            (
                "Traefik did not confirm the block route.",
                "security_enforcement_unverified",
            )
        } else {
            again
        })
    } else if !administered(site, state).await {
        Some((
            "The administration names did not answer from their own routes.",
            "security_administration_unverified",
        ))
    } else if site.stop_set() != shown {
        Some(again)
    } else {
        match shown.as_deref().map(|shown| site.lift(shown)) {
            None | Some(Ok(true)) => None,
            Some(Ok(false)) => Some(again),
            Some(Err(code)) => Some(("The emergency stop could not be lifted.", code)),
        }
    };
    if let Some((reason, code)) = failed {
        release(site, state, now, &request.actor, reason)?;
        return Err(code);
    }
    state.note(
        now,
        &request.actor,
        "activate",
        &hosts.join(", "),
        &request.reason,
        &format!(
            "Block is on trial for {} minutes. Blocks last {ban} minutes.",
            TRIAL.num_minutes()
        ),
    );
    Ok(json!({"trialUntil": deadline}))
}

/// Whether the administration names answer from their own routes while Traefik uses
/// the route file on record.
async fn administered(site: &Site, state: &State) -> bool {
    match &state.enforcement {
        Some(terms) => probe::administration(site, &terms.nonce).await,
        None => false,
    }
}

async fn confirm(
    site: &Site,
    state: &mut State,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    if state.mode != Mode::Trial {
        return Err("security_not_in_trial");
    }
    reviewed(state, request)?;
    // Count what Traefik served up to this moment.
    let _ = traffic::read(site, state, now);
    let Some(terms) = &state.enforcement else {
        return Err("security_not_in_trial");
    };
    if terms.deadline.is_none_or(|deadline| deadline <= now) {
        return Err("security_trial_expired");
    }
    let (hosts, nonce, served) = (terms.hosts.clone(), terms.nonce.clone(), terms.served);
    if !probe::enforcing(site, &hosts, &nonce).await {
        release(
            site,
            state,
            now,
            &request.actor,
            "Traefik did not confirm the block route at confirmation.",
        )?;
        return Err("security_enforcement_unverified");
    }
    if !probe::administration(site, &nonce).await {
        release(
            site,
            state,
            now,
            &request.actor,
            "The administration names did not answer from their own routes.",
        )?;
        return Err("security_administration_unverified");
    }
    // Real requests must have come through the selected names while blocking was on.
    // The trial stays, so the operator can open one of the apps and confirm again.
    if served == 0 {
        return Err("security_traffic_unverified");
    }
    state.mode = Mode::Block;
    state.revision += 1;
    if let Some(terms) = &mut state.enforcement {
        terms.deadline = None;
        terms.verified_at = Some(Utc::now());
    }
    state.note(
        now,
        &request.actor,
        "confirm",
        &hosts.join(", "),
        &request.reason,
        &format!("Block is confirmed. Traefik served {served} requests on the selected names during the trial."),
    );
    Ok(json!({"served": served}))
}

async fn observe(
    site: &Site,
    state: &mut State,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    let before = state.revision;
    release(site, state, now, &request.actor, &request.reason)?;
    state.requested = Some(Requested {
        mode: Mode::Observe,
        at: now,
        actor: request.actor.clone(),
    });
    // Every route file Traefik may still have loaded is on record now.
    let lifted = let_go(site, state).await?;
    if state.revision == before {
        state.note(
            now,
            &request.actor,
            "observe",
            "",
            &request.reason,
            "Edge was already in Observe.",
        );
    }
    Ok(json!({"open": lifted.open, "answered": lifted.answered}))
}

async fn unblock(
    site: &Site,
    state: &mut State,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    let client = request
        .client
        .as_deref()
        .and_then(address::single)
        .ok_or("security_client_invalid")?;
    let minutes = request.exempt_minutes.unwrap_or(0);
    if minutes != 0 && !(5..=1440).contains(&minutes) {
        return Err("security_duration_invalid");
    }
    if minutes > 0 {
        // An exemption that ran out makes room. One still in force is never dropped
        // for another, so a full list refuses before anything is changed.
        state.exemptions.retain(|row| row.until > now);
        let others = state.exemptions.iter().filter(|row| row.client != client);
        if others.count() >= state::EXEMPTIONS {
            return Err("security_exemptions_full");
        }
    }
    let lifted = state
        .blocks
        .iter()
        .filter(|block| block.client == client)
        .cloned()
        .collect::<Vec<_>>();
    state.blocks.retain(|block| block.client != client);
    let exempt_until = (minutes > 0).then(|| now + TimeDelta::minutes(minutes));
    if let Some(until) = exempt_until {
        state.exemptions.retain(|row| row.client != client);
        state.exemptions.push(Exemption {
            client,
            at: now,
            until,
            actor: request.actor.clone(),
            reason: request.reason.clone(),
        });
    }
    // The route is rewritten without the address and Traefik is asked which file it
    // has loaded. If it does not confirm the new file, everything is lifted instead,
    // and the lift then counts only when Traefik has let go of every earlier file.
    let mut route = "No block route exists in Observe.";
    let effective = if state.enforcement.is_none() {
        let clear = let_go(site, state).await?;
        if !clear.open || !clear.answered {
            route = "Traefik has not confirmed that it let go of an earlier block route.";
        }
        clear.open && clear.answered && !site.block.exists()
    } else if publish(site, state, now, None).await
        && state.enforcement.as_ref().is_some_and(|terms| {
            !terms.published.contains(&client)
                && fs::read_to_string(&site.block).ok().as_deref()
                    == Some(&rule::document(
                        &terms.hosts,
                        &terms.published,
                        &terms.nonce,
                    ))
        })
    {
        route =
            "Traefik answered from the new route file, which does not name the address.";
        true
    } else {
        let reason = if site.stopped() {
            route = "The emergency stop is set, so Edge returned to Observe and lifted every block.";
            "The emergency stop is set."
        } else {
            route = "Traefik did not confirm the new route file, so Edge returned to Observe and lifted every block.";
            "Traefik did not confirm the route without the lifted block."
        };
        release(site, state, now, &request.actor, reason)?;
        let clear = let_go(site, state).await?;
        clear.open && clear.answered && !site.block.exists()
    };
    let again = if exempt_until.is_some() {
        "A new detection of this address is recorded but does not block while its exemption lasts."
    } else {
        "A new detection of this address blocks it again."
    };
    let checks = json!([
        {"check": "Route file", "ok": effective, "detail": route},
        {"check": "Other rules", "ok": true,
         "detail": "No other block names this address. Each address has at most one."},
        {"check": "Network ranges", "ok": true,
         "detail": "The route names single addresses only. No range can cover this one."},
        {"check": "Cache", "ok": effective,
         "detail": "Traefik keeps no list of its own. The probe value of the new file shows which file it uses."},
        {"check": "Reimport", "ok": true,
         "detail": format!("The detection behind the block is never applied again. CrowdSec decisions are not read. {again}")},
    ]);
    state.note(
        now,
        &request.actor,
        "unblock",
        &client.to_string(),
        &request.reason,
        match (lifted.is_empty(), effective) {
            (false, true) => {
                "The block was lifted and the effect was confirmed in Traefik."
            }
            (true, true) => "The address was not blocked. Nothing blocks it now.",
            (_, false) => "The effect could not be confirmed in Traefik.",
        },
    );
    Ok(json!({
        "client": client,
        "lifted": lifted,
        "exemptUntil": exempt_until,
        "effective": effective,
        "checks": checks,
    }))
}

fn unexempt(state: &mut State, request: &Request, now: DateTime<Utc>) -> Checked<Value> {
    let client = request
        .client
        .as_deref()
        .and_then(address::single)
        .ok_or("security_client_invalid")?;
    let before = state.exemptions.len();
    state.exemptions.retain(|row| row.client != client);
    let removed = state.exemptions.len() != before;
    state.note(
        now,
        &request.actor,
        "unexempt",
        &client.to_string(),
        &request.reason,
        if removed {
            "The exemption was removed."
        } else {
            "The address had no exemption."
        },
    );
    Ok(json!({"client": client, "removed": removed}))
}

pub(super) async fn run(site: &Site, request: Request) -> Checked<Value> {
    if !plain(&request.actor, 200) || !plain(&request.reason, 500) {
        return Err("security_request_invalid");
    }
    let _lock = site.lock(Duration::from_secs(20))?;
    let now = Utc::now();
    site.beat("contact", now)?;
    let mut state = site.load()?;
    let outcome = match request.action {
        Action::Activate => activate(site, &mut state, &request, now).await,
        Action::Confirm => confirm(site, &mut state, &request, now).await,
        Action::Observe => observe(site, &mut state, &request, now).await,
        Action::Unblock => unblock(site, &mut state, &request, now).await,
        Action::Unexempt => unexempt(&mut state, &request, now),
    };
    // A refused change can still have ended in Observe, which must be on record.
    site.save(&state)?;
    settle(site, &mut state, now).await;
    site.save(&state)?;
    Ok(json!({
        "outcome": outcome?,
        "status": report::build(site, &state, Utc::now()),
    }))
}
