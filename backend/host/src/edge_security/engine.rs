//! The agent that applies detections, the guard that returns to Observe, and the
//! console command that turns enforcement off.
use super::{
    AGENT_QUIET, CONTACT_QUIET, Checked, Site,
    address::{self, Shield, Shields},
    detect::{self, Seen},
    probe::{self, Lifted},
    random, rule,
    state::{self, Block, Detection, Mode, Outcome, Returned, State},
    traffic,
};
use chrono::{DateTime, TimeDelta, Utc};
use std::{fs, io::ErrorKind, net::IpAddr, time::Duration};

const AGENT: &str = "edge:agent";
const GUARD: &str = "edge:guard";
const CONSOLE: &str = "edge:console";
/// Two runs read the clock a moment apart. A time further ahead than this was written
/// before the clock was set back.
const AHEAD: TimeDelta = TimeDelta::seconds(60);

/// Remove the route file. A file that is already gone is the wanted result.
fn remove(site: &Site) -> Checked<bool> {
    let once = || match fs::remove_file(&site.block) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err("security_route_not_removed"),
    };
    // On a workstation a reader can hold the file open for a moment, which Windows
    // refuses to remove. Linux removes a file whoever has it open.
    #[cfg(not(unix))]
    for _ in 0..40 {
        if let Ok(removed) = once() {
            return Ok(removed);
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    once()
}

/// The names and the probe value of the route file as it is on disk. A file that
/// names nothing readable is asked about on every name that can be selected.
fn on_disk(site: &Site) -> Option<(Vec<String>, String)> {
    let (names, nonce) = rule::loaded(&fs::read_to_string(&site.block).ok()?)?;
    let names = if names.is_empty() {
        site.hosts.clone()
    } else {
        names
    };
    Some((names, nonce))
}

/// Remove the route file, and put on record that Traefik may still have it loaded. The
/// file is asked for its own names and probe value, so this holds for a file no record
/// names.
fn withdraw(site: &Site, state: &mut State, now: DateTime<Utc>) -> Checked<bool> {
    let loaded = on_disk(site);
    let removed = remove(site)?;
    if let Some((hosts, nonce)) = loaded {
        state.linger(&hosts, &nonce, now);
    }
    Ok(removed)
}

/// Return to Observe: the route file goes first, then the record follows it. Nothing
/// brings blocking back but an operator who confirms it again.
pub(super) fn release(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    actor: &str,
    reason: &str,
) -> Checked<()> {
    let removed = withdraw(site, state, now)?;
    if state.mode == Mode::Observe && state.enforcement.is_none() && !removed {
        return Ok(());
    }
    let lifted = state.blocks.len();
    if let Some(terms) = state.enforcement.take() {
        state.linger(&terms.hosts, &terms.nonce, now);
    }
    state.mode = Mode::Observe;
    state.blocks.clear();
    state.revision += 1;
    state.returned = Some(Returned {
        at: now,
        reason: reason.to_owned(),
    });
    state.note(
        now,
        actor,
        "return-to-observe",
        "",
        reason,
        &format!("The block route was removed and {lifted} blocks were lifted."),
    );
    Ok(())
}

/// Ask Traefik whether it has let go of every removed route file, and forget the ones
/// it has. One it still answers from stays on record and in the status.
pub(super) async fn settle(site: &Site, state: &mut State, now: DateTime<Utc>) {
    let before = state.lingering.len();
    let mut kept = Vec::new();
    for row in std::mem::take(&mut state.lingering) {
        let lifted = probe::lifted(site, &row.hosts, &row.nonce).await;
        if !lifted.open || !lifted.answered {
            kept.push(row);
        }
    }
    state.lingering = kept;
    // While blocking is on, a row is only the file a change replaced.
    if before > 0 && state.lingering.is_empty() && state.enforcement.is_none() {
        state.note(
            now,
            AGENT,
            "route-released",
            "",
            "Traefik no longer answers from a removed block route.",
            "Nothing is refused.",
        );
    }
}

/// Ask Traefik whether it still refuses with a route file it may have loaded: the one
/// on record and every earlier one it has not let go of, each on the names it covers.
/// One further value that no file ever held shows whether Traefik answers at all.
pub(super) async fn let_go(site: &Site, state: &State) -> Checked<Lifted> {
    let mut files = state
        .enforcement
        .iter()
        .map(|terms| (&terms.hosts, &terms.nonce))
        .chain(state.lingering.iter().map(|row| (&row.hosts, &row.nonce)))
        .filter(|(_, nonce)| rule::nonce(nonce))
        .collect::<Vec<_>>();
    files.sort_unstable_by_key(|(_, nonce)| *nonce);
    files.dedup_by_key(|(_, nonce)| *nonce);
    let unused = random()?;
    files.push((&site.hosts, &unused));
    let mut all = Lifted {
        open: true,
        answered: true,
    };
    for (hosts, nonce) in files {
        let one = probe::lifted(site, hosts, nonce).await;
        all.open &= one.open;
        all.answered &= one.answered;
    }
    Ok(all)
}

/// Write the route file for the current blocks and ask Traefik whether it applies it.
/// A file that could not be written counts as one Traefik did not confirm, so every
/// caller answers a failure the same way: back to Observe. `shown` is the emergency
/// stop an operator acknowledged, which only an activation passes.
pub(super) async fn publish(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    shown: Option<&str>,
) -> bool {
    let clients = state.blocked(now);
    let (Some(terms), Ok(nonce)) = (&mut state.enforcement, random()) else {
        return false;
    };
    let hosts = terms.hosts.clone();
    let document = rule::document(&hosts, &clients, &nonce);
    let previous = std::mem::replace(&mut terms.nonce, nonce.clone());
    terms.published = clients;
    // Until Traefik confirms the new file, it can still have the previous one loaded.
    state.linger(&hosts, &previous, now);
    // The record names the file before the file exists, so a guard that runs at this
    // moment never meets a route file the record does not explain.
    if site.save(state).is_err()
        || state::replace(&site.block, document.as_bytes(), false).is_err()
    {
        return false;
    }
    // An emergency stop set while this ran has the last word, and so has whatever
    // removed or changed the file meanwhile.
    let intact = || {
        site.stop_set().as_deref() == shown
            && fs::read_to_string(&site.block).ok().as_deref() == Some(&document)
    };
    let live = intact() && probe::enforcing(site, &hosts, &nonce).await && intact();
    if live {
        state.lingering.retain(|row| row.nonce != previous);
        if let Some(terms) = &mut state.enforcement {
            terms.verified_at = Some(Utc::now());
        }
    }
    live
}

/// What a detection leads to. A block needs every answer to be known: one client, the
/// trusted proxies, the homelab's own addresses, the confirmed names and detections.
fn judge(
    site: &Site,
    state: &State,
    shields: Option<&Shields>,
    seen: &Seen,
    now: DateTime<Utc>,
) -> (Outcome, Option<Shield>, Option<IpAddr>) {
    let Some(client) = address::single(&seen.client) else {
        return (Outcome::UnknownClient, None, None);
    };
    let Some(shields) = shields else {
        return (Outcome::Unverified, None, Some(client));
    };
    if let Some(shield) = shields.of(client) {
        return (Outcome::Shielded, Some(shield), Some(client));
    }
    if state.exempt(client, now) {
        return (Outcome::Exempt, None, Some(client));
    }
    let outcome = match &state.enforcement {
        None if site.hosts.contains(&seen.host) => Outcome::WouldBlock,
        None => Outcome::OutsideScope,
        Some(terms) if seen.at < terms.since => Outcome::BeforeBlock,
        Some(terms)
            if !terms.hosts.contains(&seen.host)
                || !terms.scenarios.contains(&seen.scenario) =>
        {
            Outcome::OutsideScope
        }
        Some(_) if state.blocks.iter().any(|block| block.client == client) => {
            Outcome::AlreadyBlocked
        }
        Some(_) if state.blocks.len() >= state::BLOCKS => Outcome::Full,
        Some(_) => Outcome::Blocked,
    };
    (outcome, None, Some(client))
}

/// Record new detections and, outside Observe, block for them. Returns whether the
/// block list changed.
fn apply(
    site: &Site,
    state: &mut State,
    shields: Option<&Shields>,
    seen: Vec<Seen>,
    now: DateTime<Utc>,
) -> bool {
    let mut changed = false;
    for seen in seen {
        // One alert is one detection, however often it is read. Alert numbers that
        // started over can bring one back, and its time tells it from a new alert.
        if state
            .detections
            .iter()
            .any(|row| row.alert == seen.alert && row.at == seen.at)
        {
            continue;
        }
        let (outcome, shield, client) = judge(site, state, shields, &seen, now);
        if let (Outcome::Blocked, Some(client), Some(terms)) =
            (outcome, client, &state.enforcement)
        {
            let until = now + TimeDelta::seconds(terms.ban_seconds);
            state.blocks.push(Block {
                client,
                alert: seen.alert,
                scenario: seen.scenario.clone(),
                host: seen.host.clone(),
                since: now,
                until,
                rejected: 0,
            });
            state.note(
                now,
                AGENT,
                "block",
                &client.to_string(),
                &seen.scenario,
                &format!("Blocked for {} minutes.", terms.ban_seconds / 60),
            );
            changed = true;
        }
        state.traffic.detected(seen.at);
        state.detections.push_front(Detection {
            alert: seen.alert,
            at: seen.at,
            scenario: seen.scenario,
            client: client.map_or(seen.client, |client| client.to_string()),
            events: seen.events,
            host: seen.host,
            outcome,
            shield,
        });
    }
    state.detections.truncate(state::DETECTIONS);
    changed
}

/// Lift the blocks a newer address list protects. The homelab's own address can change
/// while a block lasts, and the block must not outlast that. Returns whether one was.
fn spare(state: &mut State, shields: Option<&Shields>, now: DateTime<Utc>) -> bool {
    let Some(shields) = shields else {
        return false;
    };
    let spared = state
        .blocks
        .iter()
        .filter(|block| shields.of(block.client).is_some())
        .map(|block| (block.client.to_string(), block.scenario.clone()))
        .collect::<Vec<_>>();
    state
        .blocks
        .retain(|block| shields.of(block.client).is_none());
    for (client, scenario) in &spared {
        state.note(
            now,
            AGENT,
            "spare",
            client,
            scenario,
            "The block was lifted: the address is now one that is never blocked.",
        );
    }
    !spared.is_empty()
}

/// Drop what has run out. Returns whether a block expired.
fn expire(state: &mut State, now: DateTime<Utc>) -> bool {
    state.exemptions.retain(|row| row.until > now);
    let expired = state
        .blocks
        .iter()
        .filter(|block| block.until <= now)
        .map(|block| {
            (
                block.client.to_string(),
                block.scenario.clone(),
                block.rejected,
            )
        })
        .collect::<Vec<_>>();
    state.blocks.retain(|block| block.until > now);
    for (client, scenario, rejected) in &expired {
        state.note(
            now,
            AGENT,
            "expire",
            client,
            scenario,
            &format!("The block ended after {rejected} refused requests."),
        );
    }
    !expired.is_empty()
}

/// One run of the agent: read what happened, block for it when blocking is confirmed,
/// and check with Traefik that the route file is what it enforces.
pub(super) async fn sync(site: &Site) -> Checked<()> {
    let _lock = site.lock(Duration::from_secs(15))?;
    let now = Utc::now();
    let mut state = site.load()?;
    if site.stopped() {
        release(site, &mut state, now, AGENT, "The emergency stop is set.")?;
    }
    if traffic::read(site, &mut state, now).is_err() {
        state.traffic.failed_at = Some(now);
    }
    let mut changed = expire(&mut state, now);
    let reading = detect::read(site, state.detector.cursor, state.detector.read_at).await;
    // An address that is blocked, or may be in this run, is judged against the
    // homelab's own addresses as they were at most a minute ago.
    let pressing = state.enforcement.is_some()
        && (!state.blocks.is_empty()
            || reading
                .as_ref()
                .is_ok_and(|reading| !reading.seen.is_empty()));
    let fresh = TimeDelta::minutes(if pressing { 1 } else { 10 });
    let mut current = state
        .own
        .learned_at
        .is_some_and(|at| at <= now && now - at <= fresh);
    if !current && let Ok(own) = site.own().await {
        state.own = own.after(&state.own);
        current = true;
    }
    let shields = site.shields(&state.own, now).ok();
    changed |= spare(&mut state, shields.as_ref(), now);
    // A reading that could not be renewed still protects what it names, and blocks
    // nobody: the homelab's own address may have changed since.
    let shields = shields.filter(|_| !pressing || current);
    match reading {
        Ok(reading) => {
            if reading.restarted {
                state.note(
                    now,
                    AGENT,
                    "detector-restart",
                    "",
                    "CrowdSec's alert numbers started over.",
                    "Alerts made after the last reading count. Earlier ones were skipped.",
                );
            }
            state.detector.cursor = reading.newest;
            state.detector.ignored += reading.ignored;
            state.detector.read_at = Some(now);
            changed |= apply(site, &mut state, shields.as_ref(), reading.seen, now);
        }
        Err(_) => state.detector.failed_at = Some(now),
    }
    if state.enforcement.is_some() {
        enforce(site, &mut state, now, changed).await?;
    }
    settle(site, &mut state, now).await;
    site.save(&state)?;
    site.beat("agent", Utc::now())
}

/// Keep the route file equal to the blocks, and keep to Observe whenever Traefik does
/// not confirm it.
async fn enforce(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    changed: bool,
) -> Checked<()> {
    let Some(terms) = &state.enforcement else {
        return Ok(());
    };
    let expected = rule::document(&terms.hosts, &terms.published, &terms.nonce);
    if fs::read_to_string(&site.block).ok().as_deref() != Some(&expected) {
        return release(
            site,
            state,
            now,
            AGENT,
            "The block route file did not match the saved state.",
        );
    }
    if changed {
        if !publish(site, state, now, None).await {
            let reason = if site.stopped() {
                "The emergency stop is set."
            } else {
                "Traefik did not confirm the changed block route."
            };
            release(site, state, now, AGENT, reason)?;
        }
        return Ok(());
    }
    // The names share one route, so one of them shows which file Traefik has loaded.
    // Each question is a line in the access log, so an unchanged file is asked about
    // once a minute.
    let (first, nonce, verified) = (
        terms.hosts[..1].to_vec(),
        terms.nonce.clone(),
        terms.verified_at,
    );
    if verified.is_some_and(|at| now - at < TimeDelta::seconds(50)) {
        return Ok(());
    }
    if probe::enforcing(site, &first, &nonce).await {
        if let Some(terms) = &mut state.enforcement {
            terms.verified_at = Some(Utc::now());
        }
    } else if verified.is_none_or(|at| now - at > TimeDelta::minutes(2)) {
        // One missed answer can be Traefik restarting. Two minutes without one means
        // the record no longer describes what Traefik does.
        release(
            site,
            state,
            now,
            AGENT,
            "Traefik stopped confirming the block route.",
        )?;
    }
    Ok(())
}

/// Why blocking may not go on, as the guard sees it without CrowdSec, the dashboard or
/// the agent.
fn expired(site: &Site, state: &State, now: DateTime<Utc>) -> Option<&'static str> {
    let Some(terms) = &state.enforcement else {
        return (state.mode != Mode::Observe)
            .then_some("The saved state named blocking without its terms.");
    };
    let ahead = |at: DateTime<Utc>| at > now + AHEAD;
    let quiet = |name: &str, limit: TimeDelta| {
        site.beaten(name).is_none_or(|at| now - at > limit)
    };
    if terms.deadline.is_some_and(|deadline| deadline <= now) {
        Some("The trial ended without confirmation.")
    } else if ahead(terms.since)
        || state.blocks.iter().any(|block| ahead(block.since))
        || ["agent", "contact"]
            .iter()
            .filter_map(|name| site.beaten(name))
            .any(ahead)
    {
        // Every deadline here is a time of day. Set back, the clock would postpone them.
        Some("The clock on Edge was set back.")
    } else if site.boot().ok().as_deref() != Some(terms.boot.as_str()) {
        Some("Edge restarted.")
    } else if terms.verified_at.is_none() && now - terms.since > AGENT_QUIET {
        // An activation saves its terms before Traefik confirms them. Terms that stay
        // unconfirmed belong to a run that never finished.
        Some("The activation ended before Traefik confirmed the block route.")
    } else if quiet("agent", AGENT_QUIET) && now - terms.since > AGENT_QUIET {
        Some("The enforcement agent stopped running.")
    } else if quiet("contact", CONTACT_QUIET) {
        Some("The dashboard lost contact with Edge.")
    } else if fs::read_to_string(&site.block).ok().as_deref()
        != Some(&rule::document(
            &terms.hosts,
            &terms.published,
            &terms.nonce,
        ))
    {
        Some("The block route file did not match the saved state.")
    } else if terms.published.iter().any(|client| {
        !state
            .blocks
            .iter()
            .any(|block| block.client == *client && block.until + AGENT_QUIET > now)
    }) {
        Some("A block outlived its expiry.")
    } else {
        None
    }
}

/// The independent return to Observe. It runs from its own timer and needs only the
/// files in its own directory. Whatever it cannot read, it treats as a reason to stop
/// blocking; a failure to remove the route file fails the unit, whose failure handler
/// removes the file without this program.
pub(super) async fn guard(site: &Site) -> Checked<()> {
    // A holder that hangs must not keep the guard from the route file.
    let lock = site.lock(Duration::from_secs(10));
    let now = Utc::now();
    let (mut state, unreadable) = match site.load() {
        Ok(state) => (state, false),
        Err(_) => (State::default(), true),
    };
    let reason = if site.stopped() {
        Some("The emergency stop is set.")
    } else if unreadable {
        Some("The saved state could not be read.")
    } else {
        expired(site, &state, now)
    };
    if let Some(reason) = reason {
        release(site, &mut state, now, GUARD, reason)?;
    } else if state.mode == Mode::Observe && withdraw(site, &mut state, now)? {
        state.note(
            now,
            GUARD,
            "return-to-observe",
            "",
            "A block route file existed in Observe.",
            "The block route was removed.",
        );
    }
    if lock.is_ok() {
        // Saved before Traefik is asked, so the return is on record whatever follows.
        site.save(&state)?;
        settle(site, &mut state, now).await;
        site.save(&state)?;
    }
    site.beat("guard", Utc::now())
}

/// The route files that do not parse as YAML. One such file keeps Traefik on its
/// previous routes, a removed block route included.
fn unreadable(site: &Site) -> Vec<String> {
    let entries = site
        .block
        .parent()
        .and_then(|directory| fs::read_dir(directory).ok());
    let mut names = entries
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            let path = entry.path();
            matches!(
                path.extension().and_then(|kind| kind.to_str()),
                Some("yml" | "yaml")
            ) && fs::read_to_string(&path).is_ok_and(|text| {
                serde_saphyr::from_str::<serde_json::Value>(&text).is_err()
            })
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .collect::<Vec<_>>();
    names.sort_unstable();
    names
}

/// The console command. It sets the emergency stop and removes the route file first,
/// using nothing but the local disk, and only then looks at Traefik and the record.
pub(super) async fn off(site: &Site) -> Checked<()> {
    // The stop comes first, so a run that writes the route file at this moment finds
    // it. The file goes whether or not the stop could be recorded.
    let marked = site.stop();
    // The names and the probe value of the file about to go, which no record may name.
    let loaded = on_disk(site);
    let removed = remove(site)?;
    println!(
        "{}",
        if marked.is_ok() {
            "Emergency stop set. CrowdSec enforcement stays off until an operator confirms Block again.".to_owned()
        } else {
            format!(
                "THE EMERGENCY STOP COULD NOT BE RECORDED in {}. The route file is removed all the same.",
                site.data.display()
            )
        }
    );
    println!(
        "Block route file: {}.",
        if removed {
            "removed"
        } else {
            "was not present"
        }
    );
    // Traefik is asked about every route file it may have loaded, not only this one.
    let mut seen = site.load().unwrap_or_default();
    if let Some((hosts, nonce)) = &loaded {
        seen.linger(hosts, nonce, Utc::now());
    }
    let lifted = let_go(site, &seen).await?;
    let traefik = match (lifted.open, lifted.answered) {
        (true, true) => "verified on 127.0.0.1 and ::1. No selected name answers from a block route.".to_owned(),
        (true, false) => "DID NOT ANSWER every question on loopback, so what it enforces could not be measured. The route file is gone, so it has nothing to block with when it starts. Run this command again once Traefik answers.".to_owned(),
        (false, _) => format!(
            "STILL ANSWERS FROM THE BLOCK ROUTE. It keeps its previous routes while it cannot read a file in its route directory. {} Repair or remove that file and Traefik lets go within seconds. Do not restart Traefik before that: it starts without routes while a file is unreadable.",
            match unreadable(site).as_slice() {
                [] => "Find the file with: journalctl -u traefik-edge -n 50.".to_owned(),
                names => format!("These do not parse: {}.", names.join(", ")),
            }
        ),
    };
    println!("Traefik: {traefik}");
    // The record is brought in line last. The guard does the same within seconds if
    // this part cannot run.
    let lock = site.lock(Duration::from_secs(5));
    // An activation that was under way when this command began lifts the stop it was
    // shown. Set again here, the stop outlasts that activation, or ends it if it runs.
    let marked = marked.and(site.stop());
    if lock.is_ok() {
        let now = Utc::now();
        // As it is now: a run that held the lock may have saved since.
        let mut state = site.load().unwrap_or_default();
        if let Some((hosts, nonce)) = &loaded {
            state.linger(hosts, nonce, now);
        }
        release(
            site,
            &mut state,
            now,
            CONSOLE,
            "Emergency stop from the console.",
        )?;
        state.note(
            now,
            CONSOLE,
            "emergency-stop",
            "",
            "Emergency stop from the console.",
            match (lifted.open, lifted.answered) {
                (true, true) => "Enforcement is off.",
                (true, false) => "The route file is gone. Traefik did not answer.",
                (false, _) => "Traefik still answered from the block route.",
            },
        );
        site.save(&state)?;
        settle(site, &mut state, now).await;
        site.save(&state)?;
    }
    if !lifted.open {
        Err("security_route_still_enforced")
    } else if !lifted.answered {
        Err("security_route_unverified")
    } else {
        marked
    }
}
