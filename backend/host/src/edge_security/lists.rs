//! The addresses CrowdSec received from its Central API: the community list, and the
//! lists the operator subscribed to in the Console. They exist only while Edge is
//! registered, and they are kept apart from the blocks Edge makes itself: another file,
//! another route, their own limit.
//!
//! Only these two origins are read. A decision somebody added by hand or imported, and
//! one CrowdSec made from an alert, is never enforced. A list entry is enforced only as
//! a ban on one address until its own expiry: a range, another kind of remediation and
//! a simulated entry are counted and left out.
use super::{
    Checked, Site,
    address::{self, Shields},
    state::{self, State},
};
use crate::command;
use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::Read,
    net::IpAddr,
    process::Stdio,
    time::Duration,
};

/// How often CrowdSec is asked for its lists. CrowdSec itself asks the Central API
/// every two hours.
pub(super) const EVERY: TimeDelta = TimeDelta::minutes(5);
/// The most addresses the list route names. Traefik keeps every address of a route in
/// memory, about six megabytes for each thousand while it loads a new file, and Edge is
/// a small machine. The free community list is three thousand addresses.
pub(super) const LIMIT: usize = 20_000;
/// What one reading may hold. A subscription can be far larger than what is enforced.
const ENTRIES: usize = 400_000;
const OUTPUT: u64 = 128 << 20;
const SOURCES: usize = 16;
pub(super) const COMMUNITY: &str = "community";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Source {
    /// `community`, or `list:` and the name the Console gave the list.
    pub key: String,
    pub name: String,
    /// Bans on single addresses that have not run out.
    pub addresses: u64,
    /// Entries that are not one address. They are never enforced.
    pub ranges: u64,
    /// Entries that are not a ban, or are simulated. They are never enforced.
    pub other: u64,
    /// When CrowdSec last received a change to this list.
    pub updated_at: Option<DateTime<Utc>>,
    /// When the last of its entries runs out if the list is not renewed.
    pub until: Option<DateTime<Utc>>,
}

/// One address: its expiry as seconds since 1970, and which source names it.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub(super) struct Entry(pub IpAddr, pub i64, pub u16);

#[derive(Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Lists {
    pub read_at: Option<DateTime<Utc>>,
    pub failed_at: Option<DateTime<Utc>>,
    /// Entries of other origins that CrowdSec holds. They are never enforced.
    pub foreign: u64,
    pub sources: Vec<Source>,
    pub entries: Vec<Entry>,
}

/// What the list route names right now.
#[derive(Default)]
pub(super) struct Wanted {
    /// Sorted and distinct.
    pub addresses: Vec<IpAddr>,
    /// When the first of them runs out.
    pub until: Option<DateTime<Utc>>,
    /// For each source, in the order of `Lists::sources`: enforced, protected, and left
    /// out because the limit was reached.
    pub tally: Vec<[u64; 3]>,
}

#[derive(Deserialize)]
struct Alert {
    created_at: Option<String>,
    decisions: Option<Vec<Decision>>,
}

#[derive(Deserialize)]
struct Decision {
    duration: Option<String>,
    origin: Option<String>,
    scenario: Option<String>,
    scope: Option<String>,
    simulated: Option<bool>,
    #[serde(rename = "type")]
    kind: Option<String>,
    value: Option<String>,
}

/// The time left as CrowdSec prints it, such as `23h59m24s` or `-3m10.5s`, in whole
/// seconds.
fn seconds(text: &str) -> Option<i64> {
    let (sign, mut rest) = match text.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, text),
    };
    if rest.is_empty() {
        return None;
    }
    let mut total = 0.0;
    while !rest.is_empty() {
        let digits = rest
            .find(|c: char| !c.is_ascii_digit() && c != '.')
            .filter(|end| *end > 0)?;
        let number = rest[..digits].parse::<f64>().ok()?;
        rest = &rest[digits..];
        let (unit, scale) = [
            ("ns", 1e-9),
            ("us", 1e-6),
            ("µs", 1e-6),
            ("ms", 1e-3),
            ("h", 3600.0),
            ("m", 60.0),
            ("s", 1.0),
        ]
        .into_iter()
        .find(|(unit, _)| rest.starts_with(unit))?;
        rest = &rest[unit.len()..];
        total += number * scale;
    }
    Some((sign * total).floor() as i64)
}

/// A list name is shown and stored, so it is plain text of a sensible length.
fn named(name: &str) -> bool {
    (1..=100).contains(&name.chars().count())
        && !name.chars().any(char::is_control)
        && name.trim() == name
}

impl Site {
    fn listing(&self) -> std::path::PathBuf {
        self.data.join("lists.json")
    }

    /// The lists as they were last read. A file that is missing or cannot be read is
    /// no list, which enforces nothing.
    pub(super) fn lists(&self) -> Lists {
        fs::read(self.listing())
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    pub(super) fn keep(&self, lists: &Lists) -> Checked<()> {
        let data = serde_json::to_vec(lists).map_err(|_| "security_write_failed")?;
        state::replace(&self.listing(), &data, true)
    }
}

/// Ask CrowdSec for every decision it holds. The answer can be far larger than what a
/// host command may return, so it goes to a private file that is removed again.
pub(super) async fn read(site: &Site, now: DateTime<Utc>) -> Checked<Lists> {
    const FAILED: &str = "security_lists_unavailable";
    let (program, fixed) = site.cscli.split_first().ok_or(FAILED)?;
    let arguments = fixed.iter().map(String::as_str).chain([
        "decisions",
        "list",
        "--all",
        "--output",
        "json",
    ]);
    let output = tempfile::Builder::new()
        .prefix(".homelab-security-")
        .suffix(".lists")
        .tempfile_in(&site.data)
        .map_err(|_| FAILED)?;
    let mut cscli =
        command::prepared(program, arguments, false, None).map_err(|_| FAILED)?;
    cscli.stdout(Stdio::from(output.reopen().map_err(|_| FAILED)?));
    #[cfg(not(target_os = "linux"))]
    site.workstation(&mut cscli);
    let status = tokio::time::timeout(Duration::from_secs(60), cscli.status())
        .await
        .map_err(|_| FAILED)?
        .map_err(|_| FAILED)?;
    if !status.success() {
        return Err(FAILED);
    }
    let mut text = Vec::new();
    output
        .as_file()
        .take(OUTPUT + 1)
        .read_to_end(&mut text)
        .map_err(|_| FAILED)?;
    if text.len() as u64 > OUTPUT {
        return Err(FAILED);
    }
    let alerts = serde_json::from_slice::<Option<Vec<Alert>>>(&text)
        .map_err(|_| FAILED)?
        .unwrap_or_default();
    let mut lists = Lists {
        read_at: Some(now),
        ..Lists::default()
    };
    let mut index = BTreeMap::<String, u16>::new();
    for alert in alerts {
        let made = alert
            .created_at
            .as_deref()
            .and_then(|at| DateTime::parse_from_rfc3339(at).ok())
            .map(|at| at.to_utc());
        for decision in alert.decisions.into_iter().flatten() {
            let (key, name) = match (decision.origin.as_deref(), decision.scenario) {
                (Some("CAPI"), _) => (
                    COMMUNITY.to_owned(),
                    "CrowdSec Community Blocklist".to_owned(),
                ),
                (Some("lists"), Some(name)) if named(&name) => {
                    (format!("list:{name}"), name)
                }
                _ => {
                    lists.foreign += 1;
                    continue;
                }
            };
            let left = decision.duration.as_deref().and_then(seconds);
            // An entry that ran out stays in CrowdSec's answer until it is flushed.
            let Some(left) = left.filter(|left| *left > 0) else {
                continue;
            };
            let at = match index.get(&key) {
                Some(at) => *at,
                None if lists.sources.len() < SOURCES => {
                    lists.sources.push(Source {
                        key: key.clone(),
                        name,
                        addresses: 0,
                        ranges: 0,
                        other: 0,
                        updated_at: None,
                        until: None,
                    });
                    let at = (lists.sources.len() - 1) as u16;
                    index.insert(key, at);
                    at
                }
                None => {
                    lists.foreign += 1;
                    continue;
                }
            };
            let source = &mut lists.sources[usize::from(at)];
            source.updated_at = source.updated_at.max(made);
            let single = decision
                .scope
                .as_deref()
                .is_some_and(|scope| scope.eq_ignore_ascii_case("ip"))
                .then(|| decision.value.as_deref().and_then(address::single))
                .flatten();
            let Some(client) = single else {
                source.ranges += 1;
                continue;
            };
            if decision.kind.as_deref() != Some("ban")
                || decision.simulated.unwrap_or(false)
            {
                source.other += 1;
                continue;
            }
            let until = now + TimeDelta::seconds(left);
            source.until = source.until.max(Some(until));
            source.addresses += 1;
            if lists.entries.len() < ENTRIES {
                lists.entries.push(Entry(client, until.timestamp(), at));
            }
        }
    }
    // The community list first, then the subscribed lists by name: this is the order
    // in which the limit is filled.
    let mut order = (0..lists.sources.len() as u16).collect::<Vec<_>>();
    order.sort_by_key(|at| {
        let key = &lists.sources[usize::from(*at)].key;
        (key != COMMUNITY, key.clone())
    });
    let place = order
        .iter()
        .enumerate()
        .map(|(place, at)| (*at, place as u16))
        .collect::<HashMap<_, _>>();
    lists.sources = order
        .iter()
        .map(|at| lists.sources[usize::from(*at)].clone())
        .collect();
    for entry in &mut lists.entries {
        entry.2 = place[&entry.2];
    }
    // CrowdSec can hold an address of one list more than once, from one reading and
    // the next. It counts once, until the last of them runs out.
    lists
        .entries
        .sort_unstable_by_key(|entry| (entry.2, entry.0, std::cmp::Reverse(entry.1)));
    lists.entries.dedup_by_key(|entry| (entry.2, entry.0));
    Ok(lists)
}

impl Lists {
    /// Drop what has run out. An address leaves the route at its own expiry, whether
    /// or not CrowdSec can be asked.
    pub(super) fn expire(&mut self, now: DateTime<Utc>) {
        let now = now.timestamp();
        let mut left = vec![0; self.sources.len()];
        self.entries.retain(|entry| {
            let lasts = entry.1 > now;
            if lasts && let Some(count) = left.get_mut(usize::from(entry.2)) {
                *count += 1;
            }
            lasts
        });
        for (source, count) in self.sources.iter_mut().zip(left) {
            source.addresses = count;
        }
    }

    /// The addresses of the confirmed lists that may be refused. An address the homelab
    /// uses itself, a proxy and an exempt address are never among them, and the limit
    /// is filled in the order of the sources.
    pub(super) fn wanted(
        &self,
        confirmed: &[String],
        shields: &Shields,
        state: &State,
        now: DateTime<Utc>,
    ) -> Wanted {
        let mut wanted = Wanted {
            tally: vec![[0; 3]; self.sources.len()],
            ..Wanted::default()
        };
        let mut first = i64::MAX;
        let mut taken = std::collections::HashSet::new();
        for Entry(client, until, at) in &self.entries {
            let Some(source) = self.sources.get(usize::from(*at)) else {
                continue;
            };
            if *until <= now.timestamp() || !confirmed.contains(&source.key) {
                continue;
            }
            let tally = &mut wanted.tally[usize::from(*at)];
            if shields.of(*client).is_some() || state.exempt(*client, now) {
                tally[1] += 1;
            } else if taken.contains(client) {
                tally[0] += 1;
            } else if taken.len() >= LIMIT {
                tally[2] += 1;
            } else {
                taken.insert(*client);
                tally[0] += 1;
                first = first.min(*until);
            }
        }
        wanted.addresses = taken.into_iter().collect();
        wanted.addresses.sort_unstable();
        wanted.until = (first != i64::MAX)
            .then(|| DateTime::from_timestamp(first, 0))
            .flatten();
        wanted
    }

    /// Which source names each address that has not run out. An address on more than
    /// one list is named by the first of the lists Edge refuses, which is the one that
    /// refuses it, and by the first of all when none of them is refused.
    pub(super) fn index(
        &self,
        enforced: &[String],
        now: DateTime<Utc>,
    ) -> HashMap<IpAddr, u16> {
        let refused = |at: u16| {
            self.sources
                .get(usize::from(at))
                .is_some_and(|source| enforced.contains(&source.key))
        };
        let mut index = HashMap::with_capacity(self.entries.len());
        for Entry(client, until, at) in &self.entries {
            if *until > now.timestamp() {
                index
                    .entry(*client)
                    .and_modify(|held| {
                        if !refused(*held) && refused(*at) {
                            *held = *at;
                        }
                    })
                    .or_insert(*at);
            }
        }
        index
    }
}
