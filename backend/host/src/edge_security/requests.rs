//! Read one chart hour on demand. Only fields retained by the Edge access log
//! have a representation on the wire. The log and its archives stay on Edge.
use super::{Checked, Site, address, rule};
use chrono::{DateTime, TimeDelta, Utc};
use flate2::read::MultiGzDecoder;
use homelab_versions::edge_requests::{Entry, Method, PAGE, Page, Query, Refusal};
use serde::Deserialize;
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    fs::File,
    io::{self, BufRead, BufReader, Read, Seek, SeekFrom},
    path::Path,
    time::{Duration, Instant},
};

const FAILED: &str = "security_log_unreadable";
// Bound work across all files, including decompression. Normal rotation is at
// midnight or 20 MiB. Under load favor recent files and report limited coverage.
const BYTES: u64 = 48 * 1024 * 1024;
const LINE: u64 = 16 * 1024;
const ARCHIVES: usize = 7;

#[derive(Deserialize)]
#[serde(rename_all = "PascalCase")]
struct Request {
    #[serde(rename = "StartUTC")]
    at: DateTime<Utc>,
    client_host: Option<String>,
    request_host: Option<String>,
    router_name: Option<String>,
    request_method: Method,
    downstream_status: u16,
    duration: Option<u64>,
    downstream_content_size: Option<u64>,
}

struct Selection {
    query: Query,
    until: DateTime<Utc>,
    search: String,
    remaining: u64,
    deadline: Instant,
    incomplete: bool,
    entries: BinaryHeap<Reverse<Entry>>,
}

impl Selection {
    fn collect(&mut self, site: &Site, raw: &[u8], offset: u64) {
        let Ok(row) = serde_json::from_slice::<Request>(raw) else {
            self.incomplete = true;
            return;
        };
        if row.at < self.query.hour || row.at >= self.until {
            return;
        }
        let client = row.client_host.as_deref().and_then(address::client);
        if client.is_some_and(|ip| ip.is_loopback()) || row.downstream_status == 429 {
            return;
        }
        if !(100..600).contains(&row.downstream_status) {
            self.incomplete = true;
            return;
        }
        let router = row.router_name.as_deref();
        let refused = match router {
            Some(rule::ROUTER) => Some(Refusal::Local),
            Some(rule::LIST_ROUTER) => Some(Refusal::List),
            _ => None,
        };
        if self.query.refused && refused.is_none() {
            return;
        }
        let host = if router == Some(rule::SIGNIN_ROUTER) {
            Some("auth.rajohan.no".to_owned())
        } else {
            row.request_host
                .as_deref()
                .map(rule::name)
                .filter(|host| site.hosts.contains(host))
        };
        if !self.search.is_empty()
            && !format!(
                "{} {} {:?} {}",
                host.as_deref().unwrap_or_default(),
                client.map(|ip| ip.to_string()).unwrap_or_default(),
                row.request_method,
                row.downstream_status,
            )
            .to_ascii_lowercase()
            .contains(&self.search)
        {
            return;
        }
        // The position in the uncompressed file and a fingerprint stay stable
        // through appends, rename and compression. A new request cannot shift
        // an older page, even when several requests start at the same instant.
        let Some(ns) = row.at.timestamp_nanos_opt() else {
            self.incomplete = true;
            return;
        };
        let id = format!("{ns:016x}{offset:016x}{}", &rule::digest(raw)[..16]);
        if self
            .query
            .before
            .as_ref()
            .is_some_and(|before| &id >= before)
            || (self.entries.len() > PAGE
                && self.entries.peek().is_some_and(|first| id <= first.0.id))
        {
            return;
        }
        self.entries.push(Reverse(Entry {
            id,
            at: row.at,
            client,
            local: client.is_some_and(address::internal),
            country: None,
            host,
            method: row.request_method,
            status: row.downstream_status,
            duration_us: row.duration.map(|ns| ns / 1_000),
            bytes: row.downstream_content_size,
            refused,
        }));
        if self.entries.len() > PAGE + 1 {
            self.entries.pop();
        }
    }

    fn scan(&mut self, site: &Site, input: impl Read, mut offset: u64) -> io::Result<()> {
        let mut reader = BufReader::new(input.take(self.remaining + 1));
        let mut line = Vec::new();
        let mut fragment = offset > 0;
        loop {
            if Instant::now() >= self.deadline {
                self.incomplete = true;
                break;
            }
            line.clear();
            let n = reader.by_ref().take(LINE).read_until(b'\n', &mut line)? as u64;
            if n == 0 {
                break;
            }
            if n > self.remaining {
                self.incomplete = true;
                self.remaining = 0;
                break;
            }
            self.remaining -= n;
            if !line.ends_with(b"\n") {
                self.incomplete = true;
                fragment = true;
            } else if fragment {
                fragment = false;
            } else {
                self.collect(site, &line, offset);
            }
            offset += n;
        }
        Ok(())
    }

    fn file(&mut self, site: &Site, path: &Path, number: usize) -> io::Result<()> {
        let mut options = File::options();
        options.read(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::custom_flags(
            &mut options,
            libc::O_NOFOLLOW | libc::O_NONBLOCK,
        );
        let mut file = options.open(path)?;
        let info = file.metadata()?;
        if !info.is_file() {
            return Err(io::Error::other(FAILED));
        }
        if DateTime::<Utc>::from(info.modified()?) < self.query.hour {
            return Ok(());
        }
        if number >= 2 {
            if info.len() > BYTES {
                self.incomplete = true;
                return Ok(());
            }
            return self.scan(site, MultiGzDecoder::new(file.take(info.len())), 0);
        }
        let offset = info.len().saturating_sub(self.remaining);
        if offset > 0 {
            self.incomplete = true;
            file.seek(SeekFrom::Start(offset))?;
        }
        self.scan(site, file.take(info.len() - offset), offset)
    }
}

#[cfg(unix)]
fn active_file(site: &Site) -> Checked<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    let info = site.access_log.symlink_metadata().map_err(|_| FAILED)?;
    Ok((info.dev(), info.ino()))
}

pub(super) fn read(site: &Site, query: Query, now: DateTime<Utc>) -> Checked<Page> {
    if !query.valid(now) {
        return Err("security_request_hour_invalid");
    }
    let mut result = Selection {
        until: query.hour + TimeDelta::hours(1),
        search: query
            .search
            .as_deref()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase(),
        query,
        remaining: BYTES,
        deadline: Instant::now() + Duration::from_secs(4),
        incomplete: false,
        entries: BinaryHeap::new(),
    };
    #[cfg(unix)]
    let active = active_file(site)?;
    result.file(site, &site.access_log, 0).map_err(|_| FAILED)?;
    let mut missing = false;
    for number in 1..=ARCHIVES {
        if result.remaining == 0 || Instant::now() >= result.deadline {
            result.incomplete = true;
            break;
        }
        let suffix = if number == 1 {
            "1".into()
        } else {
            format!("{number}.gz")
        };
        let path = site.access_log.with_added_extension(suffix);
        let remaining = result.remaining;
        match result.file(site, &path, number) {
            Err(err) if err.kind() == io::ErrorKind::NotFound => missing = true,
            Err(_) => result.incomplete = true,
            Ok(()) if missing && result.remaining < remaining => result.incomplete = true,
            Ok(()) => (),
        }
    }
    // A rename while paging must not return the active file a second time as
    // .1. Discard this read instead of issuing a cursor for inconsistent data.
    #[cfg(unix)]
    if active != active_file(site)? {
        return Err(FAILED);
    }
    let mut entries: Vec<_> = result
        .entries
        .into_sorted_vec()
        .into_iter()
        .map(|Reverse(row)| row)
        .collect();
    let more = entries.len() > PAGE;
    entries.truncate(PAGE);
    let next = entries
        .last()
        .filter(|_| more)
        .map(|entry| entry.id.clone());
    Ok(Page {
        hour: result.query.hour,
        entries,
        next,
        incomplete: result.incomplete,
    })
}
