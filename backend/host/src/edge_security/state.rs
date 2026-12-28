//! What Edge remembers between runs. Every list has a fixed length, except the route
//! files Traefik has not let go of, of which a new trial waits for none to be left.
//! Nothing here can refuse a request: only the route file does that, and the guard
//! removes it whenever this file and the route file disagree.
use super::{Checked, Site, address::Shield};
use chrono::{DateTime, Utc};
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
pub(super) const EXEMPTIONS: usize = 50;
pub(super) const HOURS: usize = 72;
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
}

/// The confirmed terms of blocking. They exist only outside Observe.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Enforcement {
    pub hosts: Vec<String>,
    /// The detections that may block, as they were listed when the operator confirmed.
    /// A detection a later release adds is not among them.
    pub scenarios: Vec<String>,
    pub ban_seconds: i64,
    /// Only detections made after this moment can block.
    pub since: DateTime<Utc>,
    pub deadline: Option<DateTime<Utc>>,
    /// The boot these terms were confirmed in. They do not outlive it.
    pub boot: String,
    /// Names the route file on disk to the probe.
    pub nonce: String,
    /// The addresses that file names.
    pub published: Vec<IpAddr>,
    /// When Traefik last answered the probe from that file.
    pub verified_at: Option<DateTime<Utc>>,
    /// Requests Traefik served on the selected names since then.
    pub served: u64,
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

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Exemption {
    pub client: IpAddr,
    pub at: DateTime<Utc>,
    pub until: DateTime<Utc>,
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
    /// Not on a selected name, or not a detection the operator confirmed.
    OutsideScope,
    /// Detected before blocking was confirmed. Such a detection never blocks later.
    BeforeBlock,
    /// The trusted proxies or the homelab's own addresses were not known at the time,
    /// so nobody is blocked.
    Unverified,
    /// The block list was full.
    Full,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Detection {
    pub alert: u64,
    pub at: DateTime<Utc>,
    pub scenario: String,
    pub client: String,
    pub events: u64,
    pub host: String,
    pub outcome: Outcome,
    pub shield: Option<Shield>,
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
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Route {
    pub requests: u64,
    pub last_at: DateTime<Utc>,
}

/// Where the access log was last read, and what it held. No address is kept here.
#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Traffic {
    pub offset: u64,
    /// The first line of the file that offset belongs to. A rotated log starts differently.
    pub head: Option<String>,
    pub read_at: Option<DateTime<Utc>>,
    pub failed_at: Option<DateTime<Utc>>,
    pub last_event_at: Option<DateTime<Utc>>,
    /// When lines were last skipped, by a rotation or by more lines than one run reads.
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
        use chrono::{DurationRound, TimeDelta};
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
        use chrono::{DurationRound, TimeDelta};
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
    pub mode: Mode,
    pub requested: Option<Requested>,
    pub returned: Option<Returned>,
    pub enforcement: Option<Enforcement>,
    pub lingering: Vec<Lingering>,
    pub blocks: Vec<Block>,
    pub exemptions: Vec<Exemption>,
    pub detections: VecDeque<Detection>,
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

    pub(super) fn exempt(&self, client: IpAddr, now: DateTime<Utc>) -> bool {
        self.exemptions
            .iter()
            .any(|row| row.client == client && row.until > now)
    }

    /// The addresses the route file must name right now.
    pub(super) fn blocked(&self, now: DateTime<Utc>) -> Vec<IpAddr> {
        let mut clients = self
            .blocks
            .iter()
            .filter(|row| row.until > now)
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

    /// Record that a part of the feature ran, or that the dashboard asked.
    pub(super) fn beat(&self, name: &str, now: DateTime<Utc>) -> Checked<()> {
        replace(&self.data.join(name), now.to_rfc3339().as_bytes(), true)
    }

    pub(super) fn beaten(&self, name: &str) -> Option<DateTime<Utc>> {
        let text = fs::read_to_string(self.data.join(name)).ok()?;
        Some(DateTime::parse_from_rfc3339(text.trim()).ok()?.to_utc())
    }

    /// The emergency stop, if it is set: what its marker holds. Each stop holds the
    /// moment it was set, so a stop set again is told apart from the one before it.
    pub(super) fn stop_set(&self) -> Option<String> {
        let marker = self.data.join(super::EMERGENCY);
        marker
            .exists()
            .then(|| fs::read_to_string(marker).unwrap_or_default())
    }

    pub(super) fn stopped(&self) -> bool {
        self.stop_set().is_some()
    }

    /// Lift the emergency stop an operator was shown, and no other. The marker is
    /// moved aside before it is read: a stop set at that moment is either the file
    /// that moved, which is put back, or a new file, which stays.
    pub(super) fn lift(&self, shown: &str) -> Checked<bool> {
        let aside = self.data.join(format!("{}.lifted", super::EMERGENCY));
        // Whatever an earlier lift left behind stops nothing and must not be in the way.
        let clear = || {
            let _ = fs::remove_file(&aside).or_else(|_| fs::remove_dir_all(&aside));
        };
        clear();
        fs::rename(self.data.join(super::EMERGENCY), &aside)
            .map_err(|_| "security_write_failed")?;
        let same = fs::read_to_string(&aside).is_ok_and(|held| held == shown);
        clear();
        if same {
            Ok(true)
        } else {
            self.stop().map(|()| false)
        }
    }

    /// Set the emergency stop.
    pub(super) fn stop(&self) -> Checked<()> {
        fs::create_dir_all(&self.data)
            .and_then(|()| {
                fs::write(self.data.join(super::EMERGENCY), Utc::now().to_rfc3339())
            })
            .map_err(|_| "security_write_failed")
    }
}
