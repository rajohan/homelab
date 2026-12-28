//! Counts from Traefik's access log: how much was served, how much the block route
//! refused, and for which client. The log keeps no path, query or header, and nothing
//! here adds one. Only the lines written since the last run are read.
use super::{Checked, Site, address, rule, state::State};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
};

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

/// A fingerprint of the first line, which a rotated file does not share.
fn head(file: &mut File) -> Checked<Option<String>> {
    const FAILED: &str = "security_log_unreadable";
    let mut first = vec![0; FIRST_LINE];
    file.seek(SeekFrom::Start(0)).map_err(|_| FAILED)?;
    let mut filled = 0;
    while filled < first.len() {
        match file.read(&mut first[filled..]).map_err(|_| FAILED)? {
            0 => break,
            count => filled += count,
        }
    }
    Ok(first[..filled]
        .iter()
        .position(|byte| *byte == b'\n')
        .map(|end| hex::encode(Sha256::digest(&first[..end]))))
}

pub(super) fn read(site: &Site, state: &mut State, now: DateTime<Utc>) -> Checked<()> {
    const FAILED: &str = "security_log_unreadable";
    let mut file = File::open(&site.access_log).map_err(|_| FAILED)?;
    let length = file.metadata().map_err(|_| FAILED)?.len();
    let traffic = &mut state.traffic;
    let Some(first) = head(&mut file)? else {
        // Nothing complete has been written yet, which is a log read to its end.
        if traffic.head.take().is_some() {
            // The file read last time is gone, and with it what was written to it since.
            traffic.gap_at = Some(now);
            traffic.broken = true;
        }
        traffic.offset = 0;
        traffic.read_at = Some(now);
        traffic.hour(now);
        return Ok(());
    };
    let mut start = match &traffic.head {
        Some(known) if *known == first && traffic.offset <= length => traffic.offset,
        Some(_) => {
            traffic.gap_at = Some(now);
            traffic.broken = true;
            0
        }
        // A new installation counts from now on and imports no history.
        None if traffic.read_at.is_none() => length,
        // The log was empty at the last reading, so every line in it is new.
        None => 0,
    };
    traffic.head = Some(first);
    let mut partial = false;
    if length - start > RUN {
        start = length - RUN;
        traffic.gap_at = Some(now);
        traffic.broken = true;
        partial = true;
    }
    let mut data = Vec::new();
    file.seek(SeekFrom::Start(start)).map_err(|_| FAILED)?;
    file.take(length - start)
        .read_to_end(&mut data)
        .map_err(|_| FAILED)?;
    // A line still being written is left for the next run.
    let complete = data
        .iter()
        .rposition(|byte| *byte == b'\n')
        .map_or(0, |end| end + 1);
    let mut lines = data[..complete].split(|byte| *byte == b'\n');
    if partial {
        lines.next();
    }
    for line in lines {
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
        let hour = state.traffic.hour(at);
        hour.requests += 1;
        if client.is_none() {
            hour.unattributed += 1;
        }
        if refused {
            hour.rejected += 1;
            if let Some(block) = state
                .blocks
                .iter_mut()
                .find(|block| Some(block.client) == client)
            {
                block.rejected += 1;
            }
        } else if let Some(terms) = &mut state.enforcement
            && at >= terms.since
            && line.status.is_some_and(|status| status < 400)
            && line
                .host
                .is_some_and(|host| terms.hosts.contains(&rule::name(&host)))
        {
            terms.served += 1;
        }
        if let Some(router) = &line.router {
            state.traffic.route(router, at);
        }
        if state.traffic.last_event_at.is_none_or(|last| last < at) {
            state.traffic.last_event_at = Some(at);
        }
    }
    state.traffic.offset = start + complete as u64;
    state.traffic.read_at = Some(now);
    // The log is read through this hour, also when the hour held no request.
    state.traffic.hour(now);
    Ok(())
}
