//! The agent that applies detections, the guard that returns to Observe, and the
//! console command that turns enforcement off.
use super::{
    AGENT_QUIET, CONTACT_QUIET, Checked, EMERGENCY, Site,
    address::{self, Shield, Shields},
    detect::{self, Seen},
    probe, random, rule,
    state::{self, Block, Detection, Lingering, Mode, Outcome, Returned, State},
    traffic,
};
use chrono::{DateTime, TimeDelta, Utc};
use std::{fs, io::ErrorKind, net::IpAddr, time::Duration};

const AGENT: &str = "edge:agent";
const GUARD: &str = "edge:guard";
const CONSOLE: &str = "edge:console";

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

/// Return to Observe: the route file goes first, then the record follows it. Nothing
/// brings blocking back but an operator who confirms it again.
pub(super) fn release(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    actor: &str,
    reason: &str,
) -> Checked<()> {
    let removed = remove(site)?;
    if state.mode == Mode::Observe && state.enforcement.is_none() && !removed {
        return Ok(());
    }
    let lifted = state.blocks.len();
    if let Some(terms) = state.enforcement.take()
        && rule::nonce(&terms.nonce)
    {
        state.lingering.push(Lingering {
            hosts: terms.hosts,
            nonce: terms.nonce,
            since: now,
        });
        // Only the newest files can still be loaded.
        let surplus = state.lingering.len().saturating_sub(4);
        state.lingering.drain(..surplus);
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
    let mut kept = Vec::new();
    for row in std::mem::take(&mut state.lingering) {
        let lifted =
            probe::lifted(site, &row.hosts, std::slice::from_ref(&row.nonce)).await;
        if lifted.open && lifted.answered {
            state.note(
                now,
                AGENT,
                "route-released",
                "",
                "Traefik no longer answers from the removed block route.",
                "Nothing is refused.",
            );
        } else {
            kept.push(row);
        }
    }
    state.lingering = kept;
}

/// Write the route file for the current blocks and ask Traefik whether it applies it.
/// A file that could not be written counts as one Traefik did not confirm, so every
/// caller answers a failure the same way: back to Observe.
pub(super) async fn publish(site: &Site, state: &mut State, now: DateTime<Utc>) -> bool {
    let clients = state.blocked(now);
    let Some(terms) = &mut state.enforcement else {
        return false;
    };
    let Ok(nonce) = random() else {
        return false;
    };
    let document = rule::document(&terms.hosts, &clients, &nonce);
    if state::replace(&site.block, document.as_bytes(), false).is_err() {
        return false;
    }
    terms.nonce = nonce;
    terms.published = clients;
    let live = probe::enforcing(site, &terms.hosts, &terms.nonce).await;
    if live {
        terms.verified_at = Some(Utc::now());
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
    if state
        .own
        .learned_at
        .is_none_or(|at| now - at > TimeDelta::minutes(10))
        && let Ok(own) = site.own().await
    {
        state.own = own;
    }
    if traffic::read(site, &mut state, now).is_err() {
        state.traffic.failed_at = Some(now);
    }
    let mut changed = expire(&mut state, now);
    let shields = site.shields(&state.own, now).ok();
    match detect::read(site, state.detector.cursor).await {
        Ok(reading) => {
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
        if !publish(site, state, now).await {
            release(
                site,
                state,
                now,
                AGENT,
                "Traefik did not confirm the changed block route.",
            )?;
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
    let quiet = |name: &str, limit: TimeDelta| {
        site.beaten(name).is_none_or(|at| now - at > limit)
    };
    if terms.deadline.is_some_and(|deadline| deadline <= now) {
        Some("The trial ended without confirmation.")
    } else if site.boot().ok().as_deref() != Some(terms.boot.as_str()) {
        Some("Edge restarted.")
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
    } else if state.mode == Mode::Observe && remove(site)? {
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
    fs::create_dir_all(&site.data).map_err(|_| "security_write_failed")?;
    fs::write(site.data.join(EMERGENCY), b"").map_err(|_| "security_write_failed")?;
    // The probe values of the file about to go, to ask Traefik about afterwards.
    let saved = site.load();
    let mut nonces = saved
        .as_ref()
        .ok()
        .and_then(|state| state.enforcement.as_ref())
        .map(|terms| terms.nonce.clone())
        .into_iter()
        .filter(|nonce| rule::nonce(nonce))
        .collect::<Vec<_>>();
    // One more that no file ever held: Traefik's answer to it shows it is serving.
    nonces.push(random()?);
    let removed = remove(site)?;
    println!(
        "Emergency stop set. CrowdSec enforcement stays off until an operator confirms Block again."
    );
    println!(
        "Block route file: {}.",
        if removed {
            "removed"
        } else {
            "was not present"
        }
    );
    let lifted = probe::lifted(site, &site.hosts, &nonces).await;
    let traefik = match (lifted.open, lifted.answered) {
        (true, true) => "verified on 127.0.0.1 and ::1. No selected name answers from the block route.".to_owned(),
        (true, false) => "did not answer on loopback. The route file is gone, so it has nothing to block with when it starts.".to_owned(),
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
    if let Ok(_lock) = site.lock(Duration::from_secs(5)) {
        let now = Utc::now();
        let mut state = saved.unwrap_or_default();
        release(
            site,
            &mut state,
            now,
            CONSOLE,
            "Emergency stop from the console.",
        )?;
        if lifted.open && lifted.answered {
            state.lingering.clear();
        }
        state.note(
            now,
            CONSOLE,
            "emergency-stop",
            "",
            "Emergency stop from the console.",
            if lifted.open {
                "Enforcement is off."
            } else {
                "Traefik still answered from the block route."
            },
        );
        site.save(&state)?;
    }
    if lifted.open {
        Ok(())
    } else {
        Err("security_route_still_enforced")
    }
}
