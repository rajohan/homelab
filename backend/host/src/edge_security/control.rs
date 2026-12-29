//! What an operator may change. The dashboard sends these after it has checked a fresh
//! second factor; nothing an alert, a log line or a timer says can reach this code.
//! Every change is measured in Traefik before it is reported, and a change that cannot
//! be measured ends in Observe.
use super::{
    AGENT_QUIET, Checked, Site, TRIAL,
    address::{self, Shields},
    central,
    detect::{self, SCENARIOS},
    engine::{let_go, publish, release, review, settle},
    lists::Lists,
    probe, random, report, rule, setup,
    state::{
        self, Administration, Enforcement, Exemption, Mode, Policy, Requested, State,
    },
    traffic,
};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    fs,
    net::IpAddr,
    time::{Duration, Instant},
};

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
    /// Install CrowdSec and start the feature's units. Safe to repeat.
    Setup,
    /// Register CrowdSec with its Central API, which sends it the free community list.
    Connect,
    /// Remove that registration from Edge, and every address it brought.
    Disconnect,
    /// Take over the exemptions another installation of Edge held.
    Restore,
}

/// An exemption as the dashboard kept it from an earlier installation.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Kept {
    client: String,
    until: Option<DateTime<Utc>>,
    reason: String,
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
    /// The external lists to refuse, as the status names them.
    #[serde(default)]
    lists: Vec<String>,
    ban_minutes: Option<i64>,
    /// The selected names the operator was shown as not asked for from outside.
    #[serde(default)]
    untried: Vec<String>,
    /// The emergency stop the operator was shown, by the moment it was set, when they
    /// turn blocking on anyway.
    emergency_acknowledged: Option<String>,
    client: Option<String>,
    exempt_minutes: Option<i64>,
    /// Exempt the address until an operator removes the exemption.
    #[serde(default)]
    exempt_lasting: bool,
    /// The CrowdSec release to install, as the Updates page lists it.
    version: Option<String>,
    #[serde(default)]
    exemptions: Vec<Kept>,
}

/// What a change is judged against besides the saved state.
struct Around<'a> {
    lists: &'a Lists,
    shields: Option<&'a Shields>,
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

/// What must hold before a route file is written, for a trial and for blocking that
/// comes back by itself: everything a trial needs is current, Traefik answers, has let
/// go of every earlier route file and refuses nothing yet, and Auth and the dashboard
/// answer as themselves. It names the boot and the Traefik process the terms are for.
pub(super) async fn clear(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
) -> Checked<(String, String)> {
    if let Some(code) = blockers(site, state, now).first() {
        return Err(*code);
    }
    settle(site, state, now).await;
    let before = let_go(site, state).await?;
    if !state.lingering.is_empty() || !before.open || !before.answered {
        return Err("security_edge_unreachable");
    }
    if administered(site, state, &random()?).await.is_err() {
        return Err("security_administration_unverified");
    }
    Ok((site.boot()?, site.traefik().await?))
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
    around: &Around<'_>,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    if state.mode != Mode::Observe {
        return Err("security_already_enforcing");
    }
    reviewed(state, request)?;
    // Only the stop the operator was shown can be lifted. One set since they looked,
    // and one set after this moment, is another stop.
    let shown = site.stop_set();
    if let Some(set) = &shown
        && request.emergency_acknowledged.as_ref() != Some(set)
    {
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
    // A list is selected by the name Edge read from CrowdSec, and by nothing else.
    let mut sources = request.lists.clone();
    sources.sort_unstable();
    sources.dedup();
    if !sources
        .iter()
        .all(|key| around.lists.sources.iter().any(|source| source.key == *key))
    {
        return Err("security_scope_invalid");
    }
    let ban = request
        .ban_minutes
        .filter(|minutes| (5..=60).contains(minutes))
        .ok_or("security_duration_invalid")?;
    let (boot, traefik) = clear(site, state, now).await?;
    let deadline = now + TRIAL;
    state.mode = Mode::Trial;
    state.revision += 1;
    state.returned = None;
    // A new trial replaces whatever was confirmed before it.
    state.policy = None;
    state.blocks.clear();
    state.requested = Some(Requested {
        mode: Mode::Block,
        at: now,
        actor: request.actor.clone(),
    });
    state.enforcement = Some(Enforcement {
        hosts: hosts.clone(),
        // Every detection that can block. One that only reports is not a term.
        scenarios: SCENARIOS
            .iter()
            .filter(|(name, ..)| !detect::reports(name))
            .map(|(name, ..)| (*name).to_owned())
            .collect(),
        lists: sources.clone(),
        ban_seconds: ban * 60,
        since: now,
        deadline: Some(deadline),
        boot,
        traefik,
        actor: request.actor.clone(),
        ..Default::default()
    });
    // Only an activation Traefik confirmed lifts the emergency stop, and only the stop
    // the operator was shown. One set since then stays and ends the activation.
    let again = (
        "The emergency stop was set during the activation.",
        "security_emergency_stop",
    );
    let published = publish(
        site,
        state,
        around.lists,
        around.shields,
        now,
        shown.as_deref(),
    )
    .await;
    let unverified = match &state.enforcement {
        Some(terms) if published => {
            let nonce = terms.nonce.clone();
            administered(site, state, &nonce).await.err()
        }
        _ => None,
    };
    let failed = if !published {
        Some(if site.stop_set() == shown {
            (
                "Traefik did not confirm the block route.",
                "security_enforcement_unverified",
            )
        } else {
            again
        })
    } else if let Some(failure) = &unverified {
        Some((failure.as_str(), "security_administration_unverified"))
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
            "Block is on trial for {} minutes. Blocks last {ban} minutes. {}",
            TRIAL.num_minutes(),
            match (sources.as_slice(), state.enforcement.as_ref()) {
                ([], _) | (_, None) => "No external list is enforced.".to_owned(),
                (sources, Some(terms)) => format!(
                    "{} addresses of {} are refused.",
                    terms.listed,
                    sources.join(", ")
                ),
            }
        ),
    );
    Ok(json!({"trialUntil": deadline}))
}

/// Ask Auth and the dashboard through Traefik with the probe value of a route file,
/// and keep what they answered. A failure says which answer was wrong.
pub(super) async fn administered(
    site: &Site,
    state: &mut State,
    nonce: &str,
) -> Result<(), String> {
    let answer = probe::administration(site, nonce).await;
    state.administration = Some(Administration {
        at: Utc::now(),
        failure: answer.clone().err(),
    });
    answer
}

async fn confirm(
    site: &Site,
    state: &mut State,
    around: &Around<'_>,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    if state.mode != Mode::Trial {
        return Err("security_not_in_trial");
    }
    reviewed(state, request)?;
    // Count what Traefik served up to this moment.
    let known = traffic::Known {
        lists: around.lists,
        index: &around.lists.index(state.enforced(), now),
        shields: around.shields,
    };
    let _ = traffic::read(site, state, &known, now);
    let Some(terms) = &state.enforcement else {
        return Err("security_not_in_trial");
    };
    if terms.deadline.is_none_or(|deadline| deadline <= now) {
        return Err("security_trial_expired");
    }
    let (hosts, nonce, listed) =
        (terms.hosts.clone(), terms.nonce.clone(), terms.listed > 0);
    if !probe::enforcing(site, &hosts, &nonce, listed).await {
        release(
            site,
            state,
            now,
            &request.actor,
            "Traefik did not confirm the block route at confirmation.",
        )?;
        return Err("security_enforcement_unverified");
    }
    if let Err(failure) = administered(site, state, &nonce).await {
        release(site, state, now, &request.actor, &failure)?;
        return Err("security_administration_unverified");
    }
    let Some(terms) = &state.enforcement else {
        return Err("security_not_in_trial");
    };
    // A request must have come from outside the homelab through a selected name while
    // blocking was on. A request from the homelab itself does not come the way a
    // visitor's does. The trial stays, so the operator can open one of the apps from
    // outside and confirm again.
    let outside = |name: &String| {
        terms
            .tried
            .get(name)
            .is_some_and(|tried| tried.answered + tried.redirected > 0)
    };
    let (tried, untried): (Vec<_>, Vec<_>) = hosts.iter().cloned().partition(outside);
    if tried.is_empty() {
        return Err("security_traffic_unverified");
    }
    // The operator confirms knowing which names nobody asked for: exactly the ones
    // Edge has no request for. Another list is not what Edge would put on record.
    let mut shown = request.untried.clone();
    shown.sort_unstable();
    shown.dedup();
    if shown != untried {
        return Err("security_state_changed");
    }
    let evidence = terms.tried.clone();
    state.policy = Some(Policy {
        hosts: terms.hosts.clone(),
        scenarios: terms.scenarios.clone(),
        lists: terms.lists.clone(),
        ban_seconds: terms.ban_seconds,
        confirmed_at: now,
        actor: request.actor.clone(),
    });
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
        &format!(
            "Block is confirmed. Asked for from outside during the trial: {}. {}",
            tried.join(", "),
            if untried.is_empty() {
                "Every selected name was.".to_owned()
            } else {
                format!("Not asked for from outside: {}.", untried.join(", "))
            }
        ),
    );
    Ok(json!({"tried": evidence, "untried": untried}))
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

/// Whether the route file on disk is the one on record and names this address nowhere.
fn absent(
    site: &Site,
    state: &State,
    around: &Around<'_>,
    client: IpAddr,
    now: DateTime<Utc>,
) -> bool {
    let Some(terms) = &state.enforcement else {
        return false;
    };
    let listed = around.shields.is_some_and(|shields| {
        around
            .lists
            .wanted(&terms.lists, shields, state, now)
            .addresses
            .contains(&client)
    });
    !terms.published.contains(&client)
        && !listed
        && fs::read(&site.block).is_ok_and(|data| rule::digest(&data) == terms.digest)
}

async fn unblock(
    site: &Site,
    state: &mut State,
    around: &Around<'_>,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    let client = request
        .client
        .as_deref()
        .and_then(address::single)
        .ok_or("security_client_invalid")?;
    let minutes = request.exempt_minutes.unwrap_or(0);
    if minutes != 0 && (request.exempt_lasting || !(5..=1440).contains(&minutes)) {
        return Err("security_duration_invalid");
    }
    let exempting = request.exempt_lasting || minutes > 0;
    // The list that refuses the address. It can be on several lists, and then the
    // index names one Edge refuses before one it only counts.
    let naming = around
        .lists
        .index(state.enforced(), now)
        .get(&client)
        .and_then(|at| around.lists.sources.get(usize::from(*at)))
        .map(|source| source.key.clone())
        .filter(|key| state.enforced().contains(key));
    // A list names the address again at every reading, so only an exemption lifts it.
    if naming.is_some() && !exempting {
        return Err("security_exemption_required");
    }
    if exempting {
        // An exemption that ran out makes room. One still in force is never dropped
        // for another, so a full list refuses before anything is changed.
        state
            .exemptions
            .retain(|row| row.until.is_none_or(|until| until > now));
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
    if exempting {
        state.exemptions.retain(|row| row.client != client);
        state.exemptions.push(Exemption {
            client,
            at: now,
            until: exempt_until,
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
    } else if publish(site, state, around.lists, around.shields, now, None).await
        && absent(site, state, around, client, now)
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
    let again = if exempting {
        "A new detection of this address is recorded but does not block while its exemption lasts."
    } else {
        "A new detection of this address blocks it again."
    };
    let other = match &naming {
        Some(key) => format!(
            "The list {key} names this address. Its exemption keeps it out of the list route at every reading."
        ),
        None => "No other block and no enforced list names this address.".to_owned(),
    };
    let checks = json!([
        {"check": "Route file", "ok": effective, "detail": route},
        {"check": "Other rules", "ok": true, "detail": other},
        {"check": "Network ranges", "ok": true,
         "detail": "Both routes name single addresses only. A range on a list is never enforced, so no range can cover this address."},
        {"check": "Cache", "ok": effective,
         "detail": "Traefik keeps no list of its own. The probe value of the new file shows which file it uses."},
        {"check": "Reimport", "ok": true,
         "detail": format!("The detection behind a block is never applied again. The lists are read again every few minutes, and an exempt address is left out each time. {again}")},
    ]);
    state.note(
        now,
        &request.actor,
        "unblock",
        &client.to_string(),
        &request.reason,
        match (lifted.is_empty() && naming.is_none(), effective) {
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
        "list": naming,
        "exempt": exempting,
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

/// Take over the exemptions the dashboard kept from an earlier installation of Edge.
/// Only an exemption comes back: no block, no mode and no terms. One that ran out, one
/// for an address that is already exempt and one beyond the limit are left out. While
/// Edge blocks, an exemption counts at once: a block on its address is lifted and the
/// route is written again without it, as when an operator lifts a block.
async fn restore(
    site: &Site,
    state: &mut State,
    around: &Around<'_>,
    request: &Request,
    now: DateTime<Utc>,
) -> Checked<Value> {
    if request.exemptions.len() > state::EXEMPTIONS {
        return Err("security_request_invalid");
    }
    state
        .exemptions
        .retain(|row| row.until.is_none_or(|until| until > now));
    let (mut restored, mut skipped) = (0, 0);
    for kept in &request.exemptions {
        let client = address::single(&kept.client)
            .filter(|_| plain(&kept.reason, 500))
            .ok_or("security_request_invalid")?;
        if kept.until.is_some_and(|until| until <= now)
            || state.exemptions.iter().any(|row| row.client == client)
            || state.exemptions.len() >= state::EXEMPTIONS
        {
            skipped += 1;
            continue;
        }
        state.exemptions.push(Exemption {
            client,
            at: now,
            until: kept.until,
            actor: request.actor.clone(),
            reason: kept.reason.clone(),
        });
        restored += 1;
    }
    // A block on an exempt address ends here, as it does when an operator lifts it.
    let (lifted, kept) = std::mem::take(&mut state.blocks)
        .into_iter()
        .partition::<Vec<_>, _>(|block| state.exempt(block.client, now));
    state.blocks = kept;
    // Nothing is refused in Observe. While Edge blocks, Traefik must confirm a route
    // file that names no exempt address, or everything is lifted instead.
    let mut route = "Edge stays in the mode it was in.";
    let effective = if state.enforcement.is_none() || (restored == 0 && lifted.is_empty())
    {
        true
    } else if publish(site, state, around.lists, around.shields, now, None).await
        && state.enforcement.as_ref().is_some_and(|terms| {
            !terms
                .published
                .iter()
                .any(|client| state.exempt(*client, now))
                && fs::read(&site.block)
                    .is_ok_and(|data| rule::digest(&data) == terms.digest)
        })
    {
        route = "Traefik answered from a new route file, which names none of them. Edge stays in the mode it was in.";
        true
    } else {
        let reason = if site.stopped() {
            route = "The emergency stop is set, so Edge returned to Observe and lifted every block.";
            "The emergency stop is set."
        } else {
            route = "Traefik did not confirm a route file without them, so Edge returned to Observe and lifted every block.";
            "Traefik did not confirm the route without the restored exemptions."
        };
        release(site, state, now, &request.actor, reason)?;
        let clear = let_go(site, state).await?;
        clear.open && clear.answered && !site.block.exists()
    };
    state.note(
        now,
        &request.actor,
        "restore",
        "",
        &request.reason,
        &format!(
            "Exemptions taken over from the earlier installation: {restored}. Left out because they had run out or were already here: {skipped}. Blocks lifted on exempt addresses: {}. {route}",
            lifted.len()
        ),
    );
    Ok(json!({
        "restored": restored,
        "skipped": skipped,
        "lifted": lifted,
        "effective": effective,
    }))
}

/// What a change that waits did, to be put on record once it is over.
enum Work {
    Setup(Checked<Value>, Option<String>),
    Connect(Checked<bool>),
    Disconnect(bool, Checked<bool>),
}

/// The setup and the two changes to CrowdSec's connection wait for a download or for
/// CrowdSec to start, which can take minutes. They hold the record only before and
/// after that. Meanwhile the agent ends blocks on time, the guard sees it run, and a
/// return to Observe does not wait.
async fn lengthy(site: &Site, request: &Request) -> Checked<Value> {
    let _works = site.hold("works", Duration::from_secs(20))?;
    let about = (request.actor.as_str(), request.reason.as_str());
    {
        let _lock = site.lock(Duration::from_secs(20))?;
        let now = Utc::now();
        site.beat("contact", now)?;
        let mut state = site.load()?;
        review(site, &mut state, now).await?;
        if matches!(request.action, Action::Disconnect) {
            // The lists leave the route and the terms first, so nothing names a list
            // Edge no longer receives, whatever happens to the rest.
            let shields = site.shields(&state.own, now).ok();
            let forgotten =
                central::forget(site, &mut state, shields.as_ref(), about.0, now).await;
            site.save(&state)?;
            forgotten?;
        }
    }
    let work = async {
        match request.action {
            Action::Setup => {
                let (outcome, note) = setup::run(site, request.version.as_deref()).await;
                Work::Setup(outcome, note)
            }
            Action::Connect => Work::Connect(central::connect(site).await),
            _ => {
                let (registered, restarted) = central::disconnect(site).await;
                Work::Disconnect(registered, restarted)
            }
        }
    };
    // The dashboard started this step and waits for its answer, and reads no status
    // meanwhile. It counts as present while the step runs and the dashboard still
    // waits for it, so that a slow download does not look like lost contact. A trial
    // still ends at its own time, and the emergency stop never looks at this.
    let patience = Duration::from_secs(match request.action {
        Action::Setup => homelab_versions::SECURITY_SETUP_WAIT,
        _ => homelab_versions::SECURITY_CONNECTION_WAIT,
    });
    let mut work = std::pin::pin!(work);
    let started = Instant::now();
    let mut present = tokio::time::interval(Duration::from_secs(60));
    let work = loop {
        tokio::select! {
            done = &mut work => break done,
            _ = present.tick() => {
                if started.elapsed() < patience {
                    let _ = site.beat("contact", Utc::now());
                }
            }
        }
    };
    // The work is done. Without Edge's record its result cannot be kept, and the
    // operator is told that, not that nothing changed.
    let _lock = site
        .lock(Duration::from_secs(60))
        .map_err(|_| "security_outcome_unrecorded")?;
    let now = Utc::now();
    let mut state = site.load()?;
    review(site, &mut state, now).await?;
    let outcome = match work {
        Work::Setup(outcome, note) => {
            if let Some(note) = note {
                state.note(now, about.0, "setup", "", about.1, &note);
            }
            outcome
        }
        Work::Connect(Ok(fresh)) => {
            central::connected(site, &mut state, fresh, about, now).await
        }
        Work::Connect(Err(code)) => {
            central::refresh(site, &mut state, now).await;
            Err(code)
        }
        Work::Disconnect(registered, restarted) => {
            central::refresh(site, &mut state, now).await;
            central::disconnected(&mut state, (registered, restarted), about, now)
        }
    };
    site.save(&state)?;
    settle(site, &mut state, now).await;
    site.save(&state)?;
    Ok(json!({
        "outcome": outcome?,
        "status": report::build(site, &state, Utc::now()).await,
    }))
}

pub(super) async fn run(site: &Site, request: Request) -> Checked<Value> {
    if !plain(&request.actor, 200) || !plain(&request.reason, 500) {
        return Err("security_request_invalid");
    }
    if matches!(
        request.action,
        Action::Setup | Action::Connect | Action::Disconnect
    ) {
        return lengthy(site, &request).await;
    }
    let _lock = site.lock(Duration::from_secs(20))?;
    let now = Utc::now();
    site.beat("contact", now)?;
    let mut state = site.load()?;
    review(site, &mut state, now).await?;
    let mut lists = site.lists();
    lists.expire(now);
    let shields = site.shields(&state.own, now).ok();
    let around = Around {
        lists: &lists,
        shields: shields.as_ref(),
    };
    let outcome = match request.action {
        Action::Activate => activate(site, &mut state, &around, &request, now).await,
        Action::Confirm => confirm(site, &mut state, &around, &request, now).await,
        Action::Observe => observe(site, &mut state, &request, now).await,
        Action::Unblock => unblock(site, &mut state, &around, &request, now).await,
        Action::Unexempt => unexempt(&mut state, &request, now),
        Action::Restore => restore(site, &mut state, &around, &request, now).await,
        Action::Setup | Action::Connect | Action::Disconnect => {
            Err("security_request_invalid")
        }
    };
    // A refused change can still have ended in Observe, which must be on record.
    site.save(&state)?;
    settle(site, &mut state, now).await;
    site.save(&state)?;
    Ok(json!({
        "outcome": outcome?,
        "status": report::build(site, &state, Utc::now()).await,
    }))
}
