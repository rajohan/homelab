//! The agent that applies detections and lists, the guard that returns to Observe, and
//! the console command that turns enforcement off.
//!
//! Edge leaves blocking in one of two ways. A return an ordinary restart or a pause in
//! contact caused keeps the terms the operator confirmed, and the agent brings them back
//! once every check an activation makes passes again. Every other return withdraws
//! them, and then only an operator who confirms Block again turns blocking on.
use super::{
    AGENT_QUIET, AHEAD, AWAY, CONTACT_QUIET, Checked, RESUME, Site,
    address::{Net, Shield, Shields},
    central, control,
    detect::{self, Seen},
    lists::{self, Lists, Wanted},
    probe::{self, Lifted},
    random, rule, setup,
    state::{
        self, Block, Counted, Detection, Enforcement, Mode, Outcome, Requested, Returned,
        State,
    },
    traffic,
};
use chrono::{DateTime, TimeDelta, Utc};
use std::{fs, io::ErrorKind, net::IpAddr, time::Duration};

const AGENT: &str = "edge:agent";
const GUARD: &str = "edge:guard";
pub(super) const CONSOLE: &str = "edge:console";
const STOPPED: &str = "The emergency stop is set.";
const DOWN: &str = "security_detection_unavailable";
/// How often Edge asks Traefik to confirm terms that came back before it gives up.
const ATTEMPTS: u8 = 3;
/// A change to the lists is written to the route at most this often. An address the
/// homelab starts using itself, and one an operator exempts, leaves at once.
const LIST_PACE: TimeDelta = TimeDelta::minutes(5);
const CLOCK: &str = "The clock on Edge was set back.";
const UNCHECKED: &str = "The addresses that are never blocked could not be read.";
const UNFINISHED: &str = "The activation ended before Traefik confirmed the block route.";
const UNCONFIRMED: &str = "Traefik did not confirm the changed block route.";
/// An address is blocked for a burst counted in its /64 when it sent at least one in
/// four of the events CrowdSec keeps of the alert, and never for fewer than three. A
/// neighbour in the same network that made a mistake or two meanwhile is not blocked,
/// and neither is anybody when the burst was spread thinner than that.
const SHARE: u64 = 4;
const FEWEST: u64 = 3;
/// A burst of refused sign-ins is reported at the lower limit before it reaches the
/// one that blocks. The second alert within this time is about the same sign-ins.
const REPORTED: TimeDelta = TimeDelta::minutes(10);
/// The Hub bucket can fire again within the local bucket's five-minute quiet period.
const SAME_BURST: TimeDelta = TimeDelta::minutes(5);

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
    let removed = once()?;
    // The removal reaches the disk, so a power loss does not bring the file back.
    #[cfg(unix)]
    if let Some(directory) = site.block.parent() {
        let _ = fs::File::open(directory).and_then(|directory| directory.sync_all());
    }
    Ok(removed)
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

/// Return to Observe: the route file goes first, then the record follows it. With
/// `resumable` the cause is one an ordinary restart explains, and then confirmed
/// blocking keeps its terms and the blocks that have not run out. A trial, terms nobody
/// confirmed and an Edge that was silent for longer than a restart takes keep nothing.
fn leave(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    actor: &str,
    reason: &str,
    resumable: bool,
) -> Checked<()> {
    let removed = withdraw(site, state, now)?;
    let confirmed = state.policy.is_some();
    let returned = |resumes, away_seconds| Returned {
        at: now,
        reason: reason.to_owned(),
        resumes,
        away_seconds,
        attempts: 0,
        confirmed,
    };
    if state.mode == Mode::Observe && state.enforcement.is_none() && !removed {
        // Nothing was blocking. What ends the wish to block still ends it.
        if !resumable && state.policy.take().is_some() {
            // The blocks that were kept to come back with the terms go with them.
            let kept = state.blocks.len();
            state.blocks.clear();
            state.revision += 1;
            state.returned = Some(returned(false, 0));
            state.note(
                now,
                actor,
                "withdraw",
                "",
                reason,
                &format!(
                    "The confirmed terms were withdrawn. Kept blocks dropped: {kept}. Blocking stays off until an operator confirms it again."
                ),
            );
        }
        return Ok(());
    }
    let away = site
        .beaten("agent")
        .map_or(i64::MAX, |at| (now - at).num_seconds().clamp(0, i64::MAX));
    let resumes = resumable
        && state.mode == Mode::Block
        && state.policy.is_some()
        && away <= AWAY.num_seconds();
    let lifted = state.blocks.len();
    if let Some(terms) = state.enforcement.take() {
        state.linger(&terms.hosts, &terms.nonce, now);
    }
    state.mode = Mode::Observe;
    if resumes {
        state.blocks.retain(|block| !block.over(now));
    } else {
        state.blocks.clear();
        state.policy = None;
    }
    state.revision += 1;
    state.returned = Some(returned(resumes, away));
    let outcome = if resumes {
        format!(
            "The block route was removed. The confirmed terms come back when every check passes. Blocks kept until then: {}.",
            state.blocks.len()
        )
    } else {
        format!("The block route was removed. Blocks lifted: {lifted}.")
    };
    state.note(now, actor, "return-to-observe", "", reason, &outcome);
    Ok(())
}

/// Return to Observe for good. Nothing brings blocking back but an operator who
/// confirms it again.
pub(super) fn release(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
    actor: &str,
    reason: &str,
) -> Checked<()> {
    leave(site, state, now, actor, reason, false)
}

/// The emergency stop also takes back what was asked for, so that the record does not
/// keep saying an operator wants Block.
fn stop(site: &Site, state: &mut State, now: DateTime<Utc>, actor: &str) -> Checked<()> {
    release(site, state, now, actor, STOPPED)?;
    if state
        .requested
        .as_ref()
        .is_some_and(|asked| asked.mode != Mode::Observe)
    {
        state.requested = Some(Requested {
            mode: Mode::Observe,
            at: now,
            actor: CONSOLE.to_owned(),
        });
    }
    Ok(())
}

/// Whether the route file on disk is the one the record describes.
fn on_record(site: &Site, terms: &Enforcement) -> bool {
    fs::read(&site.block).is_ok_and(|data| rule::digest(&data) == terms.digest)
}

/// Why the route file is not the one on record. Traefik starts without the file, so a
/// Traefik that started since the file was confirmed explains a missing one. Nothing
/// explains another file, or a missing one under the same Traefik.
async fn displaced(site: &Site, terms: &Enforcement) -> (&'static str, bool) {
    let restarted = !site.block.exists()
        && !terms.traefik.is_empty()
        && site.traefik().await.is_ok_and(|run| run != terms.traefik);
    if restarted {
        ("Traefik restarted.", true)
    } else {
        ("The block route file did not match the saved state.", false)
    }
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

/// The addresses of the confirmed lists that the route may name right now. Without the
/// addresses that are never blocked nothing can be checked against them, and then the
/// route names none.
fn listed(
    state: &State,
    lists: &Lists,
    shields: Option<&Shields>,
    now: DateTime<Utc>,
) -> Wanted {
    match (&state.enforcement, shields) {
        (Some(terms), Some(shields)) if !terms.lists.is_empty() => {
            lists.wanted(&terms.lists, shields, state, now)
        }
        _ => Wanted::default(),
    }
}

/// Write the route file for the current blocks and lists and ask Traefik whether it
/// applies it. A file that could not be written counts as one Traefik did not confirm,
/// so every caller answers a failure the same way: back to Observe. `shown` is the
/// emergency stop an operator acknowledged, which only an activation passes.
pub(super) async fn publish(
    site: &Site,
    state: &mut State,
    lists: &Lists,
    shields: Option<&Shields>,
    now: DateTime<Utc>,
    shown: Option<&str>,
) -> bool {
    let clients = state.blocked(now);
    let wanted = listed(state, lists, shields, now);
    let (Some(terms), Ok(nonce)) = (&mut state.enforcement, random()) else {
        return false;
    };
    let hosts = terms.hosts.clone();
    let guarded = site.guarded(&hosts);
    let document =
        rule::document((&hosts, &guarded), &clients, &wanted.addresses, &nonce);
    let digest = rule::digest(document.as_bytes());
    let previous = std::mem::replace(&mut terms.nonce, nonce.clone());
    let named = rule::digest_of(&wanted.addresses);
    if terms.listed_digest != named {
        terms.listed_at = Some(now);
    }
    terms.digest.clone_from(&digest);
    terms.published = clients;
    terms.listed = wanted.addresses.len() as u64;
    terms.listed_digest = named;
    terms.listed_until = wanted.until;
    terms.shielded = shields.map(Shields::digest).unwrap_or_default();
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
            && fs::read(&site.block).is_ok_and(|data| rule::digest(&data) == digest)
    };
    let live = intact()
        && probe::enforcing(site, &hosts, &nonce, !wanted.addresses.is_empty()).await
        && intact();
    if live {
        let run = site.traefik().await.unwrap_or_default();
        state.lingering.retain(|row| row.nonce != previous);
        if let Some(terms) = &mut state.enforcement {
            let at = Utc::now();
            terms.verified_at = Some(at);
            terms.live_since.get_or_insert(at);
            terms.traefik = run;
        }
    }
    live
}

/// Whom an alert gives grounds to block.
enum Named {
    /// The alert does not name what one of Edge's detections counts by.
    Nobody,
    /// One IPv4 address. Every event came from it.
    Address(IpAddr),
    /// The /64 of an IPv6 client, how many of its addresses the kept events came from,
    /// and the addresses that sent enough of them, with how many each sent.
    Network(String, u64, Vec<(IpAddr, u64)>),
}

fn named(seen: &Seen) -> Named {
    let Some(unit) = Net::parse(&seen.counted) else {
        return Named::Nobody;
    };
    if let Some(address) = unit.only().filter(IpAddr::is_ipv4) {
        return Named::Address(address);
    }
    let Some(network) = unit.sixty_four() else {
        return Named::Nobody;
    };
    let inside = seen
        .senders
        .iter()
        .filter(|(sender, _)| sender.is_ipv6() && unit.holds(*sender));
    let addresses = inside.clone().count() as u64;
    let enough = inside
        .filter(|(_, sent)| *sent >= FEWEST && sent * SHARE >= seen.kept)
        .copied()
        .collect();
    Named::Network(network, addresses, enough)
}

/// What a detection leads to for one address. A block needs every answer to be known:
/// the trusted proxies, the homelab's own addresses and the confirmed detections.
fn judge(
    state: &State,
    shields: Option<&Shields>,
    seen: &Seen,
    client: IpAddr,
    now: DateTime<Utc>,
) -> (Outcome, Option<Shield>) {
    let Some(shields) = shields else {
        return (Outcome::Unverified, None);
    };
    if let Some(shield) = shields.of(client) {
        return (Outcome::Shielded, Some(shield));
    }
    if state.exempt(client, now) {
        return (Outcome::Exempt, None);
    }
    if detect::reports(&seen.scenario) {
        return (Outcome::ReportOnly, None);
    }
    // What is left are the sign-ins Auth refused. They are not about one public name:
    // their client is kept from the names the operator selected, and never from Auth.
    let outcome = match &state.enforcement {
        None => Outcome::WouldBlock,
        Some(terms) if seen.at < terms.since => Outcome::BeforeBlock,
        Some(terms) if !terms.scenarios.contains(&seen.scenario) => Outcome::OutsideScope,
        Some(_) if state.blocks.iter().any(|block| block.client == client) => {
            Outcome::AlreadyBlocked
        }
        Some(_) if state.blocks.len() >= state::BLOCKS => Outcome::Full,
        Some(_) => Outcome::Blocked,
    };
    (outcome, None)
}

/// Record new detections and, outside Observe, block for them. Returns whether the
/// block list changed.
fn apply(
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
        // One row for each address the alert gives grounds to block, or one that says
        // why it names none.
        let (unit, rows) = match named(&seen) {
            Named::Nobody => (seen.counted.clone(), vec![(None, None)]),
            Named::Address(address) => (address.to_string(), vec![(Some(address), None)]),
            Named::Network(network, addresses, enough) => {
                let counted = |sent| Counted {
                    network: network.clone(),
                    kept: seen.kept,
                    addresses,
                    sent,
                };
                let rows = match enough.as_slice() {
                    [] => vec![(None, Some(counted(0)))],
                    enough => enough
                        .iter()
                        .map(|(address, sent)| (Some(*address), Some(counted(*sent))))
                        .collect(),
                };
                (network, rows)
            }
        };
        // A Hub match can arrive on either side of the local match, even on the
        // next reading. Retain its number without counting the burst twice. It
        // never displaces a local alert and never changes a blocking decision.
        let same =
            |row: &Detection| row.unit() == unit && (seen.at - row.at).abs() < SAME_BURST;
        // CrowdSec numbers alerts in delivery order. Either bucket can arrive
        // first, including after a second reading of a replaced database.
        if seen.scenario == detect::ATTEMPTS
            && state
                .detections
                .iter()
                .any(|row| row.scenario == detect::SIGNINS && same(row))
        {
            continue;
        }
        if seen.scenario == detect::HUB {
            let mut found = false;
            for row in state.detections.iter_mut().filter(|row| same(row)) {
                if matches!(row.scenario.as_str(), detect::ATTEMPTS | detect::SIGNINS) {
                    row.hub = Some(seen.alert);
                    found = true;
                } else if row.scenario == detect::HUB {
                    found = true;
                }
            }
            if found {
                continue;
            }
        }
        let mut hub = None;
        let before = state.detections.len();
        if matches!(seen.scenario.as_str(), detect::ATTEMPTS | detect::SIGNINS) {
            state.detections.retain(|row| {
                if row.scenario == detect::HUB && same(row) {
                    hub.get_or_insert(row.alert);
                    return false;
                }
                if seen.scenario == detect::SIGNINS
                    && row.scenario == detect::ATTEMPTS
                    && row.unit() == unit
                    && row.at <= seen.at
                    && seen.at - row.at <= REPORTED
                {
                    hub = hub.or(row.hub);
                    return false;
                }
                true
            });
        }
        if state.detections.len() == before {
            state.traffic.detected(seen.at);
        }
        for (client, counted) in rows {
            let (outcome, shield) = match (client, &counted) {
                (Some(client), _) => judge(state, shields, &seen, client, now),
                // A detection that only reports had nobody to choose.
                (None, Some(_)) if detect::reports(&seen.scenario) => {
                    (Outcome::ReportOnly, None)
                }
                (None, Some(_)) => (Outcome::NoSingleAddress, None),
                (None, None) => (Outcome::UnknownClient, None),
            };
            if let (Outcome::Blocked, Some(client), Some(terms)) =
                (outcome, client, &state.enforcement)
            {
                let until = now + TimeDelta::seconds(terms.ban_seconds);
                let minutes = terms.ban_seconds / 60;
                state.blocks.push(Block {
                    client,
                    alert: seen.alert,
                    scenario: seen.scenario.clone(),
                    host: seen.host.clone(),
                    since: now,
                    until,
                    rejected: 0,
                });
                let grounds = counted.as_ref().map_or(String::new(), |counted| {
                    format!(
                        " It sent {} of the {} requests kept of a burst counted in {}.",
                        counted.sent, counted.kept, counted.network
                    )
                });
                state.note(
                    now,
                    AGENT,
                    "block",
                    &client.to_string(),
                    &seen.scenario,
                    &format!("Blocked for {minutes} minutes.{grounds}"),
                );
                changed = true;
            }
            state.detections.push_front(Detection {
                alert: seen.alert,
                hub,
                at: seen.at,
                scenario: seen.scenario.clone(),
                client: client.map_or_else(|| unit.clone(), |client| client.to_string()),
                events: seen.events,
                host: seen.host.clone(),
                outcome,
                shield,
                counted,
            });
        }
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

/// Drop what has run out. Returns whether a block ended.
fn expire(state: &mut State, now: DateTime<Utc>) -> bool {
    state
        .exemptions
        .retain(|row| row.until.is_none_or(|until| until > now));
    let expired = state
        .blocks
        .iter()
        .filter(|block| block.over(now))
        .map(|block| {
            (
                block.client.to_string(),
                block.scenario.clone(),
                block.rejected,
            )
        })
        .collect::<Vec<_>>();
    state.blocks.retain(|block| !block.over(now));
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

/// Read the lists when they are due. Without a registration there are none, and what
/// an earlier registration left is dropped. A reading that fails keeps the last one,
/// whose addresses still run out by themselves, and so does a CrowdSec that does not
/// run, which `up` says.
async fn listing(site: &Site, up: bool, now: DateTime<Utc>) -> Lists {
    let mut lists = site.lists();
    let before = (lists.entries.len(), lists.read_at, lists.failed_at);
    if !site.registered() {
        lists = Lists::default();
    } else if lists
        .read_at
        .max(lists.failed_at)
        .is_none_or(|at| at > now || now - at >= lists::EVERY)
    {
        let read = if up {
            lists::read(site, now).await
        } else {
            Err(DOWN)
        };
        match read {
            Ok(read) => lists = read,
            Err(_) => lists.failed_at = Some(now),
        }
    }
    lists.expire(now);
    if before != (lists.entries.len(), lists.read_at, lists.failed_at) {
        let _ = site.keep(&lists);
    }
    lists
}

/// One run of the agent: read what happened, block for it when blocking is confirmed,
/// bring confirmed blocking back after a restart, and check with Traefik that the route
/// file is what it enforces.
pub(super) async fn sync(site: &Site) -> Checked<()> {
    let _lock = site.lock(Duration::from_secs(15))?;
    let now = Utc::now();
    let mut state = site.load()?;
    if state.installation.is_empty() {
        state.installation = random()?;
    }
    if site.stopped() {
        stop(site, &mut state, now, AGENT)?;
    }
    // What the guard would end, the agent ends first, whichever of the two timers
    // fires first after a pause.
    review(site, &mut state, now).await?;
    let mut changed = expire(&mut state, now);
    // A block ends on time, whatever the rest of this run has to wait for. Terms
    // Traefik never confirmed are not finished this way: they end further down.
    if changed
        && state
            .enforcement
            .as_ref()
            .is_some_and(|terms| terms.verified_at.is_some())
    {
        let mut held = site.lists();
        held.expire(now);
        let shields = site.shields(&state.own, now).ok();
        rewrite(site, &mut state, &held, shields.as_ref(), now).await?;
        site.save(&state)?;
        changed = false;
    }
    // Before CrowdSec is asked for anything: one that stopped by itself is asked to
    // start, and asking a CrowdSec that is not there takes a while.
    central::refresh(site, &mut state, now).await;
    // CrowdSec's tool keeps trying a CrowdSec that does not answer for as long as it
    // is given, and this run holds Edge's record meanwhile. So one that does not run
    // is not asked, and a change from the dashboard does not have to wait for it.
    let up = setup::running().await;
    let reading = if up {
        detect::read(site, &state.detector).await
    } else {
        Err(DOWN)
    };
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
    let lists = listing(site, up, now).await;
    let known = traffic::Known {
        lists: &lists,
        index: &lists.index(state.enforced(), now),
        shields: shields.as_ref(),
    };
    if traffic::read(site, &mut state, &known, now).is_err() {
        state.traffic.failed_at = Some(now);
    }
    changed |= spare(&mut state, shields.as_ref(), now);
    // A reading that could not be renewed still protects what it names, and blocks
    // nobody: the homelab's own address may have changed since.
    let judging = shields.as_ref().filter(|_| !pressing || current);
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
            state.detector.cursor_at = reading.newest_at;
            state.detector.ignored += reading.ignored;
            state.detector.read_at = Some(now);
            changed |= apply(&mut state, judging, reading.seen, now);
        }
        Err(_) => state.detector.failed_at = Some(now),
    }
    if state.enforcement.is_none() {
        resume(site, &mut state, &lists, shields.as_ref(), now).await?;
    } else if let Some(shields) = &shields {
        enforce(site, &mut state, &lists, shields, now, changed).await?;
    } else {
        // Nothing is refused while nobody can say which addresses are the homelab's own.
        leave(site, &mut state, now, AGENT, UNCHECKED, true)?;
    }
    settle(site, &mut state, now).await;
    site.save(&state)?;
    site.measure(&state, &lists, Utc::now());
    site.beat("agent", Utc::now())
}

/// Bring the confirmed terms back after a return an ordinary restart caused. Every
/// check an activation makes must pass first, and Traefik must confirm the route as it
/// does for an activation. Only blocks that have not run out come back, and only a
/// detection made from now on can block.
async fn resume(
    site: &Site,
    state: &mut State,
    lists: &Lists,
    shields: Option<&Shields>,
    now: DateTime<Utc>,
) -> Checked<()> {
    let (Some(policy), Some(returned)) = (state.policy.clone(), state.returned.clone())
    else {
        return Ok(());
    };
    if state.mode != Mode::Observe || !returned.resumes {
        return Ok(());
    }
    // The agent wrote its last record at the end of its last run. A gap longer than a
    // restart takes means Edge was switched off or restored since the terms were kept.
    let silent = site.beaten("agent").is_none_or(|at| now - at > AWAY);
    if silent || now - returned.at > RESUME || returned.attempts >= ATTEMPTS {
        let reason = if silent {
            "Edge was silent for longer than a restart takes."
        } else if returned.attempts >= ATTEMPTS {
            "Traefik did not confirm the block route when blocking was to come back."
        } else {
            "The checks did not pass in time for blocking to come back by itself."
        };
        state.policy = None;
        state.blocks.clear();
        state.revision += 1;
        state.returned = Some(Returned {
            resumes: false,
            reason: format!("{} {reason}", returned.reason),
            ..returned
        });
        state.note(
            now,
            AGENT,
            "withdraw",
            "",
            reason,
            "The confirmed terms were withdrawn. Blocking stays off until an operator confirms it again.",
        );
        return Ok(());
    }
    // Until every check an activation makes passes, the next run looks again.
    if shields.is_none()
        || site
            .beaten("contact")
            .is_none_or(|at| now - at > CONTACT_QUIET)
    {
        return Ok(());
    }
    let Ok((boot, traefik)) = control::clear(site, state, now).await else {
        return Ok(());
    };
    state.blocks.retain(|block| !block.over(now));
    state.mode = Mode::Block;
    state.revision += 1;
    state.enforcement = Some(Enforcement {
        hosts: policy.hosts.clone(),
        scenarios: policy.scenarios.clone(),
        lists: policy.lists.clone(),
        ban_seconds: policy.ban_seconds,
        since: now,
        boot,
        traefik,
        actor: policy.actor.clone(),
        ..Default::default()
    });
    if !publish(site, state, lists, shields, now, None).await {
        // Traefik may still be starting. The next runs try again, a few times.
        leave(
            site,
            state,
            now,
            AGENT,
            "Traefik did not confirm the block route when blocking came back.",
            true,
        )?;
        if let Some(row) = &mut state.returned
            && row.resumes
        {
            row.at = returned.at;
            row.reason = returned.reason;
            row.attempts = returned.attempts + 1;
        }
        return Ok(());
    }
    let nonce = state
        .enforcement
        .as_ref()
        .map(|terms| terms.nonce.clone())
        .unwrap_or_default();
    if let Err(failure) = control::administered(site, state, &nonce).await {
        return release(site, state, now, AGENT, &failure);
    }
    state.returned = None;
    state.note(
        now,
        AGENT,
        "resume",
        &policy.hosts.join(", "),
        &returned.reason,
        &format!(
            "Every check passed, so the terms confirmed by {} are in force again. Blocks that came back: {}.",
            policy.actor,
            state.blocks.len()
        ),
    );
    Ok(())
}

/// Keep the route file equal to the blocks and the lists, and keep to Observe whenever
/// Traefik does not confirm it.
async fn enforce(
    site: &Site,
    state: &mut State,
    lists: &Lists,
    shields: &Shields,
    now: DateTime<Utc>,
    mut changed: bool,
) -> Checked<()> {
    let Some(terms) = &state.enforcement else {
        return Ok(());
    };
    // An activation saves its terms before Traefik confirms them. Terms without that
    // confirmation belong to a run that never finished, and the agent does not finish
    // it.
    if terms.verified_at.is_none() {
        return release(site, state, now, AGENT, UNFINISHED);
    }
    if !on_record(site, terms) {
        let (reason, resumable) = displaced(site, terms).await;
        return leave(site, state, now, AGENT, reason, resumable);
    }
    if !terms.lists.is_empty() {
        let wanted = lists.wanted(&terms.lists, shields, state, now);
        let named = rule::digest_of(&wanted.addresses);
        // What a list adds or drops waits for the pace. An address the homelab uses
        // itself since the file was written leaves at once.
        changed |= named != terms.listed_digest
            && (terms.shielded != shields.digest()
                || terms.listed_at.is_none_or(|at| now - at >= LIST_PACE));
        // A list that names the same addresses for longer leaves the file as it is,
        // and the first of them to run out is a later one.
        if named == terms.listed_digest
            && let Some(terms) = &mut state.enforcement
        {
            terms.listed_until = wanted.until;
        }
    }
    if changed {
        return rewrite(site, state, lists, Some(shields), now).await;
    }
    let Some(terms) = &state.enforcement else {
        return Ok(());
    };
    // The names share one route, so one of them shows which file Traefik has loaded.
    // Each question is a line in the access log, so an unchanged file is asked about
    // once a minute.
    let (first, nonce, verified, listed) = (
        terms.hosts[..1].to_vec(),
        terms.nonce.clone(),
        terms.verified_at,
        terms.listed > 0,
    );
    if verified.is_some_and(|at| now - at < TimeDelta::seconds(50)) {
        return Ok(());
    }
    if probe::enforcing(site, &first, &nonce, listed).await {
        if let Some(terms) = &mut state.enforcement {
            terms.verified_at = Some(Utc::now());
        }
    } else if verified.is_none_or(|at| now - at > TimeDelta::minutes(2)) {
        // One missed answer can be Traefik restarting. Two minutes without one means
        // the record no longer describes what Traefik does.
        leave(
            site,
            state,
            now,
            AGENT,
            "Traefik stopped confirming the block route.",
            true,
        )?;
    }
    Ok(())
}

/// Write the route file again for the blocks and lists as they are now. A Traefik
/// that does not confirm it for a moment is a health problem, and the terms come back
/// once it does.
async fn rewrite(
    site: &Site,
    state: &mut State,
    lists: &Lists,
    shields: Option<&Shields>,
    now: DateTime<Utc>,
) -> Checked<()> {
    if publish(site, state, lists, shields, now, None).await {
        Ok(())
    } else if site.stopped() {
        stop(site, state, now, AGENT)
    } else {
        leave(site, state, now, AGENT, UNCONFIRMED, true)
    }
}

/// What the guard does first, for the agent and for a change an operator asks for:
/// blocking that may not go on ends before anything else happens, so nothing writes a
/// route file where the guard would have removed one.
pub(super) async fn review(
    site: &Site,
    state: &mut State,
    now: DateTime<Utc>,
) -> Checked<()> {
    if let Some((reason, resumable)) = expired(site, state, now).await {
        leave(site, state, now, GUARD, reason, resumable)?;
        site.save(state)?;
    }
    // The record is in line with the clock again, and the times start over.
    site.steady(now);
    Ok(())
}

/// Whether a time on record lies ahead of the clock. Every deadline here is a time of
/// day, which a clock that was set back would postpone.
fn set_back(site: &Site, state: &State, now: DateTime<Utc>) -> bool {
    let ahead = |at: DateTime<Utc>| at > now + AHEAD;
    state
        .enforcement
        .as_ref()
        .is_some_and(|terms| ahead(terms.since))
        || state
            .returned
            .as_ref()
            .is_some_and(|returned| ahead(returned.at))
        || state.blocks.iter().any(|block| ahead(block.since))
        || ["agent", "contact", "guard"]
            .iter()
            .filter_map(|name| site.beaten(name))
            .any(ahead)
}

/// Why blocking may not go on, as the guard sees it without CrowdSec, the dashboard or
/// the agent, and whether the cause is one an ordinary restart explains.
async fn expired(
    site: &Site,
    state: &State,
    now: DateTime<Utc>,
) -> Option<(&'static str, bool)> {
    let Some(terms) = &state.enforcement else {
        return if state.mode != Mode::Observe {
            Some(("The saved state named blocking without its terms.", false))
        } else if state.policy.is_some() && set_back(site, state, now) {
            // Terms that wait to come back are measured by the same clock.
            Some((CLOCK, false))
        } else {
            None
        };
    };
    let quiet = |name: &str, limit: TimeDelta| {
        site.beaten(name).is_none_or(|at| now - at > limit)
    };
    if terms.deadline.is_some_and(|deadline| deadline <= now) {
        Some(("The trial ended without confirmation.", false))
    } else if set_back(site, state, now) {
        Some((CLOCK, false))
    } else if site.boot().ok().as_deref() != Some(terms.boot.as_str()) {
        Some(("Edge restarted.", true))
    } else if terms.verified_at.is_none() && now - terms.since > AGENT_QUIET {
        // An activation saves its terms before Traefik confirms them. Terms that stay
        // unconfirmed belong to a run that never finished.
        Some((UNFINISHED, false))
    } else if quiet("agent", AGENT_QUIET) && now - terms.since > AGENT_QUIET {
        Some(("The enforcement agent stopped running.", true))
    } else if quiet("contact", CONTACT_QUIET) {
        Some(("The dashboard lost contact with Edge.", true))
    } else if !on_record(site, terms) {
        Some(displaced(site, terms).await)
    } else if terms.published.iter().any(|client| {
        !state
            .blocks
            .iter()
            .any(|block| block.client == *client && block.until + AGENT_QUIET > now)
    }) {
        Some(("A block outlived its expiry.", false))
    } else if terms
        .listed_until
        .is_some_and(|until| until + LIST_PACE + AGENT_QUIET < now)
    {
        Some(("A listed address outlived its expiry.", false))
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
    if site.stopped() {
        stop(site, &mut state, now, GUARD)?;
    } else if unreadable {
        release(
            site,
            &mut state,
            now,
            GUARD,
            "The saved state could not be read.",
        )?;
    } else if let Some((reason, resumable)) = expired(site, &state, now).await {
        leave(site, &mut state, now, GUARD, reason, resumable)?;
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
        site.steady(now);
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
        stop(site, &mut state, now, CONSOLE)?;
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
