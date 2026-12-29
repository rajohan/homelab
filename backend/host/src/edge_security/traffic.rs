//! Counts from Traefik's access log: how much was served, how much the two routes
//! refused, for which client, and during a trial which names were asked for from
//! outside the homelab. The log keeps no path, query or header, and nothing here adds
//! one. Only the lines written since the last run are read.
use super::{
    Checked, Site,
    address::{self, Shield, Shields},
    lists::Lists,
    rule,
    state::{LogPosition, State},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom},
    net::IpAddr,
    path::Path,
};

/// What a request is judged against: the lists as they are now, and the addresses that
/// are never blocked. Without the second nobody can be told from the homelab itself.
pub(super) struct Known<'a> {
    pub lists: &'a Lists,
    pub index: &'a HashMap<IpAddr, u16>,
    pub shields: Option<&'a Shields>,
}

/// One run reads at most this much. More than that between two runs is skipped and
/// shown as a gap, so a flood cannot hold the run or its lock.
const RUN: u64 = 8 * 1024 * 1024;
const FIRST_LINE: usize = 4096;

#[derive(Deserialize)]
struct Line {
    #[serde(rename = "ClientHost")]
    client: Option<String>,
    #[serde(rename = "DownstreamStatus")]
    status: Option<u16>,
    #[serde(rename = "RequestHost")]
    host: Option<String>,
    #[serde(rename = "RouterName")]
    router: Option<String>,
    #[serde(rename = "StartUTC")]
    start: Option<DateTime<Utc>>,
}

const FAILED: &str = "security_log_unreadable";

struct Log {
    file: File,
    end: LogPosition,
}

struct Tail {
    position: LogPosition,
    data: Vec<u8>,
    skipped: bool,
    unfinished: bool,
}

impl Log {
    fn open(path: &Path) -> Checked<Self> {
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = options.open(path).map_err(|_| FAILED)?;
        let meta = file.metadata().map_err(|_| FAILED)?;
        if !meta.is_file() {
            return Err(FAILED);
        }
        #[cfg(unix)]
        let file_id = {
            use std::os::unix::fs::MetadataExt;
            Some((meta.dev(), meta.ino()))
        };
        #[cfg(not(unix))]
        let file_id = None;

        // Fingerprint only bytes in this snapshot. A long first line can be
        // identified by its fixed prefix before its terminating newline arrives.
        let mut first = vec![0; meta.len().min(FIRST_LINE as u64) as usize];
        file.read_exact(&mut first).map_err(|_| FAILED)?;
        let head = first
            .iter()
            .position(|byte| *byte == b'\n')
            .or((first.len() == FIRST_LINE).then_some(FIRST_LINE))
            .map(|end| rule::digest(&first[..end]));
        Ok(Self {
            file,
            end: LogPosition {
                offset: meta.len(),
                head,
                file_id,
            },
        })
    }

    fn continues(&self, saved: &LogPosition) -> bool {
        saved.offset <= self.end.offset
            && (saved.file_id.is_none() || saved.file_id == self.end.file_id)
            && (saved.head.is_none() || saved.head == self.end.head)
    }

    fn tail(mut self, offset: u64, limit: u64) -> Checked<Tail> {
        let start = offset.max(self.end.offset.saturating_sub(limit));
        let mut data = vec![0; (self.end.offset - start) as usize];
        self.file.seek(SeekFrom::Start(start)).map_err(|_| FAILED)?;
        self.file.read_exact(&mut data).map_err(|_| FAILED)?;
        let complete = data
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        let unfinished = complete < data.len();
        self.end.offset = start + complete as u64;
        data.truncate(complete);
        if start > offset
            && let Some(end) = data.iter().position(|byte| *byte == b'\n')
        {
            // The budget cut into a line. Never count a fragment as a request.
            data.drain(..=end);
        }
        Ok(Tail {
            position: self.end,
            data,
            skipped: start > offset,
            unfinished,
        })
    }
}

pub(super) fn read(
    site: &Site,
    state: &mut State,
    known: &Known,
    now: DateTime<Utc>,
) -> Checked<()> {
    let log = Log::open(&site.access_log)?;
    let traffic = &mut state.traffic;
    let (start, previous) = if traffic.read_at.is_none() && log.end.head.is_some() {
        // Skip existing history on installation. An unfinished short first
        // line stays at offset zero until it can be read in full.
        (log.end.offset, None)
    } else if log.continues(&traffic.current) {
        (traffic.current.offset, traffic.rotated.as_ref())
    } else {
        (0, Some(&traffic.current))
    };

    // logrotate renames before signalling Traefik and delays compression by one
    // rotation. Snapshot the active file first, then drain the matching .1. Until
    // Traefik writes to the new file, keep following both across syncs.
    let waiting = log.end.offset == 0;
    let remaining = RUN.saturating_sub(log.end.offset - start);
    let current = log.tail(start, RUN)?;
    let rotated = previous.and_then(|saved| {
        let old = Log::open(&site.access_log.with_added_extension("1")).ok()?;
        if !old.continues(saved) {
            return None;
        }
        old.tail(saved.offset, remaining).ok()
    });
    if current.skipped
        || (previous.is_some() && rotated.is_none())
        || rotated
            .as_ref()
            .is_some_and(|old| old.skipped || (!waiting && old.unfinished))
    {
        traffic.gap_at = Some(now);
        traffic.broken = true;
    }
    for tail in rotated.iter().chain([&current]) {
        count(site, state, known, now, &tail.data);
    }
    let traffic = &mut state.traffic;
    traffic.current = current.position;
    traffic.rotated = rotated.filter(|_| waiting).map(|old| old.position);
    traffic.read_at = Some(now);
    // The log is read through this hour, also when the hour held no request.
    traffic.hour(now);
    Ok(())
}

fn count(site: &Site, state: &mut State, known: &Known, now: DateTime<Utc>, data: &[u8]) {
    for line in data.split_inclusive(|byte| *byte == b'\n') {
        let Ok(line) = serde_json::from_slice::<Line>(line) else {
            continue;
        };
        let at = line.start.unwrap_or(now);
        let client = line.client.as_deref().and_then(address::client);
        let refused = line.router.as_deref() == Some(rule::ROUTER);
        // Edge's own questions to Traefik are not somebody using an app, whichever
        // route answered them.
        if client.is_some_and(|client| client.is_loopback()) {
            continue;
        }
        let listing = line.router.as_deref() == Some(rule::LIST_ROUTER);
        let host = line.host.as_deref().map(rule::name).unwrap_or_default();
        // Which list names this client, unless the client is one that is never blocked.
        let source = client.and_then(|client| {
            let at = usize::from(*known.index.get(&client)?);
            let spared = known
                .shields
                .is_none_or(|shields| shields.of(client).is_some())
                || state.exempt(client, now);
            let source = known.lists.sources.get(at).filter(|_| !spared)?;
            Some(source.key.clone())
        });
        let matched =
            !refused && !listing && source.is_some() && site.hosts.contains(&host);
        let hour = state.traffic.hour(at);
        hour.requests += 1;
        hour.unattributed += u64::from(client.is_none());
        hour.rejected += u64::from(refused);
        hour.listed += u64::from(listing);
        hour.matched += u64::from(matched);
        if refused {
            if let Some(block) = state
                .blocks
                .iter_mut()
                .find(|block| Some(block.client) == client)
            {
                block.rejected += 1;
            }
        } else if let Some(client) = client.filter(|_| listing || matched) {
            // The list that named an address when it was refused may be gone since.
            state.hit(
                client,
                source.as_deref().unwrap_or("list"),
                &host,
                at,
                listing,
            );
        }
        // During the trial every selected name keeps its own count, by where the
        // request came from. A client that cannot be placed is no evidence.
        if !refused
            && !listing
            && let Some(terms) = &mut state.enforcement
            && terms.deadline.is_some()
            // A request counts from the moment Traefik first refused with the route,
            // not from the moment the trial was asked for. It is on record only once
            // it is answered, which can be several probes after it began.
            && terms.live_since.is_some_and(|live| at >= live)
            && terms.hosts.contains(&host)
            && let Some(status) = line.status.filter(|status| *status < 400)
            && let (Some(client), Some(shields)) = (client, known.shields)
        {
            let tried = terms.tried.entry(host).or_default();
            match shields.of(client) {
                None => {
                    if status < 300 || status == 304 {
                        tried.answered += 1;
                    } else {
                        tried.redirected += 1;
                    }
                    tried.last_outside_at = tried.last_outside_at.max(Some(at));
                }
                Some(Shield::Unroutable) => {}
                Some(_) => tried.inside += 1,
            }
        }
        if let Some(router) = &line.router {
            state.traffic.route(router, at);
        }
        if state.traffic.last_event_at.is_none_or(|last| last < at) {
            state.traffic.last_event_at = Some(at);
        }
    }
}
