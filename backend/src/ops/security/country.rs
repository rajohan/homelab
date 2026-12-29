//! Optional, coarse IP location. Only the UTC month leaves the worker. This
//! table is used for display and never participates in a security decision.
use super::super::http;
use chrono::{Datelike, Months, NaiveDate, Utc};
use flate2::read::GzDecoder;
use std::{
    io::{BufRead, BufReader, Read},
    net::IpAddr,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

/// Contiguous in the source file. An upper bound and the two-letter code
/// suffice, without keeping addresses as strings or allocating per record.
type Range = ([u8; 16], [u8; 2]);

#[derive(Default)]
pub(super) struct Countries {
    v4: Vec<Range>,
    v6: Vec<Range>,
}

fn number(addr: IpAddr) -> u128 {
    match addr {
        IpAddr::V4(v4) => v4.to_bits().into(),
        IpAddr::V6(v6) => v6.to_bits(),
    }
}

impl Countries {
    fn parse(bytes: &[u8]) -> Option<Self> {
        let mut table = Self::default();
        let mut reader = BufReader::new(GzDecoder::new(bytes));
        let mut line = String::new();
        while reader.by_ref().take(100).read_line(&mut line).ok()? != 0 {
            if line.len() >= 100 || table.v4.len() + table.v6.len() >= 1_200_000 {
                return None;
            }
            let mut fields = line.trim_end().split(',');
            let from: IpAddr = fields.next()?.parse().ok()?;
            let to: IpAddr = fields.next()?.parse().ok()?;
            let code: [u8; 2] = fields.next()?.as_bytes().try_into().ok()?;
            if fields.next().is_some()
                || !code.iter().all(u8::is_ascii_uppercase)
                || from.is_ipv4() != to.is_ipv4()
                || from > to
            {
                return None;
            }
            let rows = if from.is_ipv4() {
                &mut table.v4
            } else {
                &mut table.v6
            };
            let expected = match rows.last() {
                Some((end, _)) => u128::from_be_bytes(*end).checked_add(1)?,
                None => 0,
            };
            if number(from) != expected {
                return None;
            }
            rows.push((number(to).to_be_bytes(), code));
            line.clear();
        }
        if u128::from_be_bytes(table.v4.last()?.0) != u128::from(u32::MAX)
            || table.v6.last()?.0 != [255; 16]
        {
            return None;
        }
        table.v4.shrink_to_fit();
        table.v6.shrink_to_fit();
        Some(table)
    }

    pub(super) fn lookup(&self, client: &str) -> Option<String> {
        let address = client.parse::<IpAddr>().ok()?.to_canonical();
        let rows = match address {
            IpAddr::V4(ip)
                if !ip.is_private()
                    && !ip.is_link_local()
                    && !ip.is_loopback()
                    && !ip.is_documentation()
                    && !ip.is_multicast()
                    && !ip.is_unspecified() =>
            {
                &self.v4
            }
            IpAddr::V6(ip)
                if (ip.segments()[0] & 0xe000) == 0x2000
                    && ip.segments()[..2] != [0x2001, 0x0db8] =>
            {
                &self.v6
            }
            _ => return None,
        };
        let key = number(address).to_be_bytes();
        let (_, code) = rows.get(rows.partition_point(|(end, _)| *end < key))?;
        (*code != *b"ZZ").then(|| String::from_utf8_lossy(code).into_owned())
    }
}

async fn download(month: NaiveDate) -> Option<Countries> {
    let url = format!(
        "https://download.db-ip.com/free/dbip-country-lite-{}.csv.gz",
        month.format("%Y-%m")
    );
    let response = http::client().ok()?.get(url).send().await.ok()?;
    let bytes = http::body(response, 10 * 1024 * 1024).await.ok()?;
    tokio::task::spawn_blocking(move || Countries::parse(&bytes))
        .await
        .ok()?
}

struct Cache {
    ready: Option<(NaiveDate, Arc<Countries>)>,
    retry: Option<Instant>,
}

static CACHE: Mutex<Cache> = Mutex::new(Cache {
    ready: None,
    retry: None,
});

/// Loading the public table must never delay a read from Edge or the five-minute
/// safety check. Keep the previous month during publication gaps, then expire it.
pub(super) fn current(connected: bool) -> Option<Arc<Countries>> {
    let month = Utc::now().date_naive().with_day(1)?;
    let prior = month.checked_sub_months(Months::new(1))?;
    let now = Instant::now();
    let mut cache = CACHE.lock().ok()?;
    let ready = cache
        .ready
        .as_ref()
        .filter(|(when, _)| *when >= prior && *when <= month);
    let current = ready.map(|(_, data)| data.clone());
    if connected
        && ready.is_none_or(|(when, _)| *when != month)
        && cache.retry.is_none_or(|next| now >= next)
    {
        let cold = current.is_none();
        cache.retry = Some(now + Duration::from_secs(6 * 3600));
        tokio::spawn(async move {
            let loaded = match download(month).await {
                Some(data) => Some((month, data)),
                None if cold => download(prior).await.map(|data| (prior, data)),
                None => None,
            };
            if let Some((version, data)) = loaded
                && let Ok(mut cache) = CACHE.lock()
            {
                cache.ready = Some((version, Arc::new(data)));
            }
        });
    }
    current
}
