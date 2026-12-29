//! What Edge remembers between runs. Every list has a fixed length, except the route
//! files Traefik has not let go of, of which a new trial waits for none to be left.
//! Nothing here can refuse a request: only the route file does that, and the guard
//! removes it whenever this file and the route file disagree.
use super::{Checked, Site, address::Shield};
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, VecDeque},
    fs,
    io::Write,
    net::{IpAddr, Ipv4Addr, Ipv6Addr},
    path::Path,
};

pub(super) const DETECTIONS: usize = 300;
pub(super) const HISTORY: usize = 300;
/// Blocks are for single clients that stand out. A longer list is a flood, where a
/// short ban on single addresses is the wrong tool.
pub(super) const BLOCKS: usize = 50;
/// A block ends at the agent's first run that is this close to the time the block was
/// given. The agent runs every 20 seconds, reads CrowdSec before it writes the route,
/// and Traefik takes a moment to load a changed file. With this lead the address is
/// served again before that time.
const LEAD: TimeDelta = TimeDelta::seconds(40);
pub(super) const EXEMPTIONS: usize = 50;
pub(super) const HOURS: usize = 72;
/// The listed clients that came by most recently.
pub(super) const HITS: usize = 100;
const ROUTERS: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Mode {
    /// Detections are recorded and nothing is refused.
    #[default]
    Observe,
    /// Blocking, until the operator confirms it or the deadline returns to Observe.
    Trial,
    Block,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Requested {
    pub mode: Mode,
    pub at: DateTime<Utc>,
    pub actor: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Returned {
    pub at: DateTime<Utc>,
    pub reason: String,
    /// The cause was an ordinary restart or a pause in contact, so Edge brings the
    /// confirmed terms back by itself once every check passes.
    pub resumes: bool,
    /// How long Edge had been silent when the return was noticed. A restart takes
    /// minutes; a state that comes back after longer than that is not continued.
    pub away_seconds: i64,
    /// How often Edge tried to bring the terms back and Traefik did not confirm them.
    pub attempts: u8,
    /// Whether the blocking that ended had been confirmed. A trial nobody confirmed is
    /// over, and nothing about it is left to want.
    pub confirmed: bool,
}

/// The last time Auth and the dashboard were asked through Traefik.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Administration {
    pub at: DateTime<Utc>,
    /// What was wrong with the first answer that was, in a sentence.
    pub failure: Option<String>,
}

/// What the operator confirmed with "Keep blocking": the wish to block, apart from
/// whether Edge blocks right now. It survives a return to Observe that an ordinary
/// restart caused. An emergency stop, a chosen Observe and a failed check remove it.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Policy {
    pub hosts: Vec<String>,
    pub scenarios: Vec<String>,
    pub lists: Vec<String>,
    pub ban_seconds: i64,
    pub confirmed_at: DateTime<Utc>,
    pub actor: String,
}

/// What Traefik served on one selected name during the trial, by where the request
/// came from. No address is kept.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Tried {
    /// From outside the homelab, answered with the content or "not modified".
    pub answered: u64,
    /// From outside the homelab, answered with a redirect. That is the whole answer of
    /// a short link, and it is also how an app sends a visitor to sign in.
    pub redirected: u64,
    /// From the homelab's own networks and addresses. Such a request does not come the
    /// way a visitor's does.
    pub inside: u64,
    pub last_outside_at: Option<DateTime<Utc>>,
}

/// The terms Edge blocks on. They exist only outside Observe. New terms name what is
/// asked for, and everything about a route file is empty until one is written.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Enforcement {
    pub hosts: Vec<String>,
    /// The detections that may block, as they were listed when the operator confirmed.
    /// A detection a later release adds is not among them.
    pub scenarios: Vec<String>,
    /// The external lists whose addresses are refused, as the operator confirmed them.
    /// A list that appears later is not among them.
    pub lists: Vec<String>,
    pub ban_seconds: i64,
    /// Only detections made after this moment can block.
    pub since: DateTime<Utc>,
    pub deadline: Option<DateTime<Utc>>,
    /// The boot these terms were confirmed in. They do not outlive it.
    pub boot: String,
    /// Names the route file on disk to the probe.
    pub nonce: String,
    /// The fingerprint of that file as it was written. A file with another one is not
    /// the file on record.
    pub digest: String,
    /// The addresses that file names for a local block.
    pub published: Vec<IpAddr>,
    /// How many addresses it names from the lists, and their fingerprint.
    pub listed: u64,
    pub listed_digest: String,
    /// When the first of those runs out.
    pub listed_until: Option<DateTime<Utc>>,
    /// When the list part of the file last changed.
    pub listed_at: Option<DateTime<Utc>>,
    /// The fingerprint of the addresses that are never blocked, as the file was made.
    pub shielded: String,
    /// The Traefik process that file was written for. A Traefik that started since
    /// began without the file.
    pub traefik: String,
    /// When Traefik last answered the probe from that file.
    pub verified_at: Option<DateTime<Utc>>,
    /// When Traefik first answered the probe from a file of these terms. What the
    /// trial counts as asked for starts here. A later probe does not move it, so a
    /// request that is still being answered when Edge asks again keeps its place.
    pub live_since: Option<DateTime<Utc>>,
    /// What Traefik served on each selected name during the trial.
    pub tried: BTreeMap<String, Tried>,
    pub actor: String,
}

/// A route file that was removed or replaced, until Traefik shows it has let go of it.
/// Traefik keeps its previous routes while any file in its directory cannot be read, so
/// removing or replacing the file is not by itself proof of what Traefik refuses.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lingering {
    pub hosts: Vec<String>,
    pub nonce: String,
    pub since: DateTime<Utc>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Block {
    pub client: IpAddr,
    pub alert: u64,
    pub scenario: String,
    pub host: String,
    pub since: DateTime<Utc>,
    pub until: DateTime<Utc>,
    pub rejected: u64,
}

impl Block {
    /// Whether the block has ended, which is a little before the time it was given.
    pub(super) fn over(&self, now: DateTime<Utc>) -> bool {
        self.until <= now + LEAD
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Exemption {
    pub client: IpAddr,
    pub at: DateTime<Utc>,
    /// Without an end the exemption lasts until an operator removes it.
    pub until: Option<DateTime<Utc>>,
    pub actor: String,
    pub reason: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Outcome {
    /// Observe: this client would have been blocked.
    WouldBlock,
    Blocked,
    AlreadyBlocked,
    /// An address that is never blocked. The detection names which kind.
    Shielded,
    Exempt,
    /// The log did not name one client, so nobody is blocked.
    UnknownClient,
    /// Outside the blocking scope an operator confirmed.
    OutsideScope,
    /// Detected before blocking was confirmed. Such a detection never blocks later.
    BeforeBlock,
    /// The trusted proxies or the homelab's own addresses were not known at the time,
    /// so nobody is blocked.
    Unverified,
    /// The block list was full.
    Full,
    /// The events were counted in the /64 of an IPv6 client, and no single address
    /// sent enough of them, so nobody is blocked.
    NoSingleAddress,
    /// A detection that only reports. No block is made for it.
    ReportOnly,
}

/// How the events CrowdSec keeps of one alert were spread over the /64 of an IPv6
/// client, which is what they were counted in.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Counted {
    pub network: String,
    /// How many events CrowdSec keeps of the alert.
    pub kept: u64,
    /// How many addresses of the network they came from.
    pub addresses: u64,
    /// How many of them the client of the detection sent. Nothing when the detection
    /// names no single address.
    pub sent: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detection {
    pub alert: u64,
    /// Independent, report-only Hub alert for the same sign-in burst.
    pub hub: Option<u64>,
    pub at: DateTime<Utc>,
    pub scenario: String,
    /// The one address a block names. A detection without one has here what the alert
    /// names: the /64 its events were counted in.
    pub client: String,
    pub events: u64,
    pub host: String,
    pub outcome: Outcome,
    pub shield: Option<Shield>,
    /// For an IPv6 client, the /64 the events were counted in.
    pub counted: Option<Counted>,
}

impl Detection {
    /// What CrowdSec counted the events by: the /64 of an IPv6 client, or the address.
    pub(super) fn unit(&self) -> &str {
        match &self.counted {
            Some(counted) => &counted.network,
            None => &self.client,
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Hour {
    pub hour: DateTime<Utc>,
    pub requests: u64,
    pub rejected: u64,
    pub unattributed: u64,
    /// Counted here when a detection is made, so the count outlasts the listed details.
    pub detections: u64,
    /// Refused because the client is on an external list.
    pub listed: u64,
    /// Served to a client on an external list that Edge does not refuse: in Observe, or
    /// a list the operator has not confirmed.
    pub matched: u64,
}

/// One client on an external list that asked for a public app. Its requests are counted
/// as one row, so a client that keeps asking does not fill the list.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Hit {
    pub client: IpAddr,
    pub source: String,
    pub host: String,
    pub first_at: DateTime<Utc>,
    pub last_at: DateTime<Utc>,
    pub requests: u64,
    pub refused: u64,
}

/// What CrowdSec learned about its connection to the Central API when it last started.
/// It signs in once at every start, and an operator can start it again to ask anew.
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Central {
    /// Whether this run of CrowdSec got the registration. It starts without it when
    /// the Central API does not accept the sign-in, because it would not start at all.
    pub connected: bool,
    pub checked_at: Option<DateTime<Utc>>,
    /// Whether CrowdSec could sign in to the Central API at that moment.
    pub reached: Option<bool>,
    pub reached_at: Option<DateTime<Utc>>,
    /// Whether the Console counts this CrowdSec as part of an account.
    pub enrolled: bool,
    pub plan: String,
    /// When Edge last tried to get a CrowdSec that runs without its registration
    /// connected, and how often it started CrowdSec again for that.
    pub tried_at: Option<DateTime<Utc>>,
    pub restarts: u8,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Route {
    pub requests: u64,
    pub last_at: DateTime<Utc>,
}

/// Position immediately after the last line consumed from a single Traefik log.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct LogPosition {
    pub offset: u64,
    /// Fingerprint of the first line. Also identifies files read before an ID was recorded.
    pub head: Option<String>,
    /// Device and inode identify a log even before its first line has been written.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_id: Option<(u64, u64)>,
}

/// Where the access log was last read, and what it held. No address is kept here.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Traffic {
    #[serde(flatten)]
    pub current: LogPosition,
    /// Traefik can still write to the renamed file until it reopens the new one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotated: Option<LogPosition>,
    pub read_at: Option<DateTime<Utc>>,
    pub failed_at: Option<DateTime<Utc>>,
    pub last_event_at: Option<DateTime<Utc>>,
    /// When the reader last skipped data or could not establish continuity.
    pub gap_at: Option<DateTime<Utc>>,
    /// Lines were skipped after the newest hour on record, so the hours up to the next
    /// line that is read stay without a record.
    pub broken: bool,
    /// One record for every hour the log was read through, also an hour without a
    /// request. An hour without a record was not read.
    pub hours: VecDeque<Hour>,
    pub routes: BTreeMap<String, Route>,
}

impl Traffic {
    /// The record of the hour the log is read at. The hours since the newest record get
    /// an empty one each, because every line of them has been read, unless lines were
    /// skipped on the way.
    pub(super) fn hour(&mut self, at: DateTime<Utc>) -> &mut Hour {
        use chrono::DurationRound;
        let step = TimeDelta::hours(1);
        let hour = at.duration_trunc(step).unwrap_or(at);
        let newest = self.hours.back().map(|last| last.hour);
        if newest.is_none_or(|last| last < hour) {
            let mut next = match newest {
                Some(last) if !self.broken => {
                    (last + step).max(hour - step * (HOURS as i32 - 1))
                }
                _ => hour,
            };
            while next <= hour {
                self.hours.push_back(Hour {
                    hour: next,
                    ..Hour::default()
                });
                next += step;
            }
            while self.hours.len() > HOURS {
                self.hours.pop_front();
            }
        }
        self.broken = false;
        // A request is logged when it ends and counts in the hour it began, while that
        // hour is on record. Otherwise it counts in the newest hour.
        let index = self
            .hours
            .iter()
            .rposition(|row| row.hour == hour)
            .unwrap_or(self.hours.len().saturating_sub(1));
        &mut self.hours[index]
    }

    /// Count one detection in the hour it was made. Without a record of that hour it
    /// counts in the newest one, so that no hour looks read that was not.
    pub(super) fn detected(&mut self, at: DateTime<Utc>) {
        use chrono::DurationRound;
        let hour = at.duration_trunc(TimeDelta::hours(1)).unwrap_or(at);
        if self.hours.is_empty() {
            self.hours.push_back(Hour {
                hour,
                ..Hour::default()
            });
        }
        let index = self
            .hours
            .iter()
            .rposition(|row| row.hour == hour)
            .unwrap_or(self.hours.len() - 1);
        self.hours[index].detections += 1;
    }

    pub(super) fn route(&mut self, name: &str, at: DateTime<Utc>) {
        if let Some(route) = self.routes.get_mut(name) {
            route.requests += 1;
            route.last_at = at;
        } else if self.routes.len() < ROUTERS {
            self.routes.insert(
                name.to_owned(),
                Route {
                    requests: 1,
                    last_at: at,
                },
            );
        }
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Own {
    pub ipv4: Option<Ipv4Addr>,
    pub ipv6: Vec<Ipv6Addr>,
    pub learned_at: Option<DateTime<Utc>>,
}

impl Own {
    /// A reading without a global IPv6 address keeps the ones the reading before it
    /// had. The home network does not leave its prefix because Edge lost its address
    /// for a moment, and one protected network too many refuses nobody.
    pub(super) fn after(mut self, last: &Self) -> Self {
        let global = |ip: &Ipv6Addr| ip.segments()[0] & 0xe000 == 0x2000;
        if !self.ipv6.iter().any(global) {
            self.ipv6.extend(last.ipv6.iter().copied().filter(global));
        }
        self
    }
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detector {
    pub read_at: Option<DateTime<Utc>>,
    pub failed_at: Option<DateTime<Utc>>,
    /// The newest CrowdSec alert already handled. An older one is never applied again.
    pub cursor: u64,
    /// When CrowdSec made that alert. The same number with another time is an alert of
    /// another database.
    pub cursor_at: Option<DateTime<Utc>>,
    /// CrowdSec records that are not Edge detections: manual, imported or foreign ones.
    pub ignored: u64,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Entry {
    pub at: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub reason: String,
    pub outcome: String,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct State {
    /// Counts mode changes, so a request reviewed against an older mode is refused.
    pub revision: u64,
    /// Names this installation. A record with another name was made by another Edge.
    pub installation: String,
    pub mode: Mode,
    pub requested: Option<Requested>,
    pub returned: Option<Returned>,
    pub policy: Option<Policy>,
    pub enforcement: Option<Enforcement>,
    /// Asked before and after an activation, at its confirmation and before blocking
    /// comes back by itself. Nothing else moves it: Traefik's answer about a route
    /// file is `Enforcement::verified_at`.
    pub administration: Option<Administration>,
    pub lingering: Vec<Lingering>,
    pub blocks: Vec<Block>,
    pub exemptions: Vec<Exemption>,
    pub detections: VecDeque<Detection>,
    pub hits: VecDeque<Hit>,
    pub central: Central,
    pub detector: Detector,
    pub traffic: Traffic,
    pub own: Own,
    pub history: VecDeque<Entry>,
}

impl State {
    pub(super) fn note(
        &mut self,
        at: DateTime<Utc>,
        actor: &str,
        action: &str,
        target: &str,
        reason: &str,
        outcome: &str,
    ) {
        self.history.push_front(Entry {
            at,
            actor: actor.to_owned(),
            action: action.to_owned(),
            target: target.to_owned(),
            reason: reason.to_owned(),
            outcome: outcome.to_owned(),
        });
        self.history.truncate(HISTORY);
    }

    /// Put a route file on record that Traefik may still have loaded.
    pub(super) fn linger(&mut self, hosts: &[String], nonce: &str, since: DateTime<Utc>) {
        if super::rule::nonce(nonce)
            && !self.lingering.iter().any(|row| row.nonce == nonce)
        {
            self.lingering.push(Lingering {
                hosts: hosts.to_vec(),
                nonce: nonce.to_owned(),
                since,
            });
        }
    }

    /// The lists Edge refuses right now.
    pub(super) fn enforced(&self) -> &[String] {
        self.enforcement
            .as_ref()
            .map_or(&[], |terms| terms.lists.as_slice())
    }

    pub(super) fn exempt(&self, client: IpAddr, now: DateTime<Utc>) -> bool {
        self.exemptions
            .iter()
            .any(|row| row.client == client && row.until.is_none_or(|until| until > now))
    }

    /// Count one request of a listed client.
    pub(super) fn hit(
        &mut self,
        client: IpAddr,
        source: &str,
        host: &str,
        at: DateTime<Utc>,
        refused: bool,
    ) {
        let found = self.hits.iter().position(|row| row.client == client);
        let mut row = match found.and_then(|index| self.hits.remove(index)) {
            Some(row) => row,
            None => Hit {
                client,
                source: source.to_owned(),
                host: host.to_owned(),
                first_at: at,
                last_at: at,
                requests: 0,
                refused: 0,
            },
        };
        row.requests += 1;
        row.refused += u64::from(refused);
        row.last_at = row.last_at.max(at);
        row.source = source.to_owned();
        row.host = host.to_owned();
        self.hits.push_front(row);
        self.hits.truncate(HITS);
    }

    /// The addresses the route file must name right now.
    pub(super) fn blocked(&self, now: DateTime<Utc>) -> Vec<IpAddr> {
        let mut clients = self
            .blocks
            .iter()
            .filter(|row| !row.over(now))
            .map(|row| row.client)
            .collect::<Vec<_>>();
        clients.sort_unstable();
        clients.dedup();
        clients
    }
}

/// Write beside the target and rename over it, so a reader sees the old or the new
/// content and never a part of one. The staged name has no extension Traefik loads.
pub(super) fn replace(path: &Path, data: &[u8], private: bool) -> Checked<()> {
    const FAILED: &str = "security_write_failed";
    let parent = path.parent().ok_or(FAILED)?;
    let mut staged = tempfile::Builder::new()
        .prefix(".homelab-security-")
        .suffix(".staged")
        .tempfile_in(parent)
        .map_err(|_| FAILED)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = if private { 0o600 } else { 0o644 };
        staged
            .as_file()
            .set_permissions(fs::Permissions::from_mode(mode))
            .map_err(|_| FAILED)?;
    }
    #[cfg(not(unix))]
    let _ = private;
    staged.write_all(data).map_err(|_| FAILED)?;
    staged.as_file().sync_all().map_err(|_| FAILED)?;
    // On a workstation a reader can hold the target open for a moment, which Windows
    // refuses to replace. Linux replaces a file whoever has it open.
    #[cfg(not(unix))]
    for _ in 0..40 {
        match staged.persist(path) {
            Ok(_) => return Ok(()),
            Err(error) => staged = error.file,
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    staged.persist(path).map_err(|_| FAILED)?;
    Ok(())
}

impl Site {
    fn state(&self) -> std::path::PathBuf {
        self.data.join("state.json")
    }

    /// A missing file is a new installation, which starts in Observe.
    pub(super) fn load(&self) -> Checked<State> {
        match fs::read(self.state()) {
            Ok(data) => {
                serde_json::from_slice(&data).map_err(|_| "security_state_unreadable")
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                Ok(State::default())
            }
            Err(_) => Err("security_state_unreadable"),
        }
    }

    pub(super) fn save(&self, state: &State) -> Checked<()> {
        let data = serde_json::to_vec(state).map_err(|_| "security_write_failed")?;
        replace(&self.state(), &data, true)
    }

    /// Record that a part of the feature ran, or that the dashboard asked. A record
    /// that lies ahead of the clock was written before the clock was set back. It stays
    /// as it is, so whichever run comes first cannot erase what shows the guard that.
    pub(super) fn beat(&self, name: &str, now: DateTime<Utc>) -> Checked<()> {
        if self.beaten(name).is_some_and(|at| at > now + super::AHEAD) {
            return Ok(());
        }
        replace(&self.data.join(name), now.to_rfc3339().as_bytes(), true)
    }

    /// Start every record over at this moment, once a clock that was set back has been
    /// answered.
    pub(super) fn steady(&self, now: DateTime<Utc>) {
        for name in ["agent", "contact", "guard"] {
            if self.beaten(name).is_some_and(|at| at > now + super::AHEAD) {
                let _ = replace(&self.data.join(name), now.to_rfc3339().as_bytes(), true);
            }
        }
    }

    pub(super) fn beaten(&self, name: &str) -> Option<DateTime<Utc>> {
        let text = fs::read_to_string(self.data.join(name)).ok()?;
        Some(DateTime::parse_from_rfc3339(text.trim()).ok()?.to_utc())
    }

    /// The name the marker has while a lift looks at it.
    fn aside(&self) -> std::path::PathBuf {
        self.data.join(format!("{}.lifted", super::EMERGENCY))
    }

    /// The emergency stop, if it is set: what its marker holds. Each stop holds the
    /// moment it was set, so a stop set again is told apart from the one before it. A
    /// lift that was cut short leaves the marker under its other name, and that stop
    /// still stands.
    pub(super) fn stop_set(&self) -> Option<String> {
        [self.data.join(super::EMERGENCY), self.aside()]
            .into_iter()
            .find(|marker| marker.exists())
            .map(|marker| fs::read_to_string(marker).unwrap_or_default())
    }

    pub(super) fn stopped(&self) -> bool {
        self.stop_set().is_some()
    }

    /// Lift the emergency stop an operator was shown, and no other. A marker that
    /// holds another stop is not touched. The one that was shown is moved aside and
    /// read again there: a stop set at that moment is a new file, which stays, or the
    /// file that moved, which is put back. At every moment one of the two names
    /// exists, so a run that is cut short here leaves the stop set.
    pub(super) fn lift(&self, shown: &str) -> Checked<bool> {
        const FAILED: &str = "security_write_failed";
        let marker = self.data.join(super::EMERGENCY);
        let aside = self.aside();
        let held = |path: &Path| fs::read_to_string(path).is_ok_and(|held| held == shown);
        // What an earlier lift left behind is a stop nobody lifted.
        if aside.exists() && !marker.exists() {
            fs::rename(&aside, &marker).map_err(|_| FAILED)?;
        }
        if !held(&marker) {
            return Ok(false);
        }
        fs::rename(&marker, &aside).map_err(|_| FAILED)?;
        if held(&aside) {
            fs::remove_file(&aside).map_err(|_| FAILED)?;
            return Ok(true);
        }
        if marker.exists() {
            fs::remove_file(&aside).map_err(|_| FAILED)?;
        } else {
            fs::rename(&aside, &marker).map_err(|_| FAILED)?;
        }
        Ok(false)
    }

    /// Set the emergency stop. The marker is written whole and reaches the disk before
    /// this returns, so a power loss right after the console command keeps the stop.
    pub(super) fn stop(&self) -> Checked<()> {
        const FAILED: &str = "security_write_failed";
        let marker = self.data.join(super::EMERGENCY);
        let moment = Utc::now().to_rfc3339();
        fs::create_dir_all(&self.data).map_err(|_| FAILED)?;
        // A disk without room for a new file can still take a few bytes in an old one.
        replace(&marker, moment.as_bytes(), true)
            .or_else(|_| fs::write(&marker, &moment).map_err(|_| FAILED))?;
        #[cfg(unix)]
        fs::File::open(&self.data)
            .and_then(|directory| directory.sync_all())
            .map_err(|_| FAILED)?;
        Ok(())
    }
}
