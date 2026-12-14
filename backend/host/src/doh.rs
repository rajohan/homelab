//! Certificate-verified DNS-over-HTTPS checks of the AdGuard nodes (RFC 8484 and RFC 1035).
//!
//! Every request goes to a literal address while TLS still verifies `dns.home.rajohan.no`,
//! so a check never depends on the resolver it is testing. No proxy is used.
use crate::Result;
use futures_util::StreamExt;
use reqwest_mcp::{
    Client, StatusCode,
    header::{ACCEPT, CONTENT_TYPE},
    redirect::Policy,
};
use std::{
    collections::{HashMap, HashSet},
    fmt::Write,
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, UdpSocket},
    path::Path,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const SERVER: &str = "dns.home.rajohan.no";
const INTERNAL: &str = "pve.home.rajohan.no";
const INTERNAL_ADDRESS: Ipv4Addr = Ipv4Addr::new(10, 77, 10, 10);
pub(crate) const PRIMARY: Ipv4Addr = Ipv4Addr::new(10, 77, 10, 13);
pub(crate) const RESERVE: Ipv4Addr = Ipv4Addr::new(10, 77, 10, 12);
const MEDIA: &str = "application/dns-message";
const MAX_DNS: usize = 65535;
const A: u16 = 1;
const OUTPUT: &str = "/var/lib/node_exporter/textfile_collector/adguard-doh.prom";

type Labels = Vec<Vec<u8>>;

fn invalid<T>() -> Result<T> {
    Err("invalid_dns_response".into())
}

/// An A query with recursion desired. DoH correlates messages through HTTP, so RFC 8484
/// recommends the identifier zero there.
fn question(domain: &str, id: u16) -> Result<(Labels, Vec<u8>)> {
    let labels = domain
        .trim_end_matches('.')
        .split('.')
        .map(|label| label.to_ascii_lowercase().into_bytes())
        .collect::<Labels>();
    let plain = |label: &Vec<u8>| {
        (1..=63).contains(&label.len())
            && label
                .iter()
                .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
    };
    if !labels.iter().all(plain)
        || labels.iter().map(|l| l.len() + 1).sum::<usize>() > 254
    {
        return Err("invalid_dns_name".into());
    }
    let mut wire = Vec::new();
    for field in [id, 0x0100, 1, 0, 0, 0] {
        wire.extend(field.to_be_bytes());
    }
    for label in &labels {
        wire.push(label.len() as u8);
        wire.extend(label);
    }
    wire.push(0);
    wire.extend(A.to_be_bytes());
    wire.extend(1u16.to_be_bytes());
    Ok((labels, wire))
}

fn short(packet: &[u8], offset: usize) -> Result<u16> {
    match packet.get(offset..offset + 2) {
        Some(bytes) => Ok(u16::from_be_bytes([bytes[0], bytes[1]])),
        None => invalid(),
    }
}

/// The name that starts at `start`, lower-cased, and the offset after it.
fn name_at(packet: &[u8], start: usize) -> Result<(Labels, usize)> {
    let (mut offset, mut end, mut expanded) = (start, None, 1);
    let mut parts = Vec::new();
    let mut seen = HashSet::new();
    for _ in 0..128 {
        let Some(&length) = packet.get(offset) else {
            return invalid();
        };
        if !seen.insert(offset) {
            return invalid();
        }
        let length = usize::from(length);
        if length & 0xC0 == 0xC0 {
            let target = usize::from(short(packet, offset)? & 0x3FFF);
            // A pointer may only lead backwards, and never into the header.
            if target < 12 || target >= offset {
                return invalid();
            }
            end.get_or_insert(offset + 2);
            offset = target;
        } else if length == 0 {
            return Ok((parts, end.unwrap_or(offset + 1)));
        } else {
            let Some(label) = packet.get(offset + 1..offset + 1 + length) else {
                return invalid();
            };
            expanded += length + 1;
            if length > 63 || expanded > 255 {
                return invalid();
            }
            parts.push(label.to_ascii_lowercase());
            offset += length + 1;
        }
    }
    invalid()
}

/// The A answers for the question, following aliases. A malformed reply, an error code
/// or a reply to another question is rejected.
fn answers(packet: &[u8], labels: &Labels, id: u16) -> Result<HashSet<Ipv4Addr>> {
    if !(12..=MAX_DNS).contains(&packet.len()) {
        return invalid();
    }
    let flags = short(packet, 2)?;
    // A response to a standard query, not truncated, with the reserved bit clear.
    if short(packet, 0)? != id
        || flags & 0x8000 == 0
        || flags & (0x7800 | 0x0200 | 0x0040) != 0
        || short(packet, 4)? != 1
    {
        return invalid();
    }
    if flags & 0xF != 0 {
        return Err("dns_server_error".into());
    }
    let (asked, mut offset) = name_at(packet, 12)?;
    if &asked != labels || short(packet, offset)? != A || short(packet, offset + 2)? != 1
    {
        return invalid();
    }
    offset += 4;
    let mut records = Vec::new();
    let mut aliases = HashMap::new();
    for section in 0..3 {
        for _ in 0..short(packet, 6 + 2 * section)? {
            let (owner, after) = name_at(packet, offset)?;
            let (kind, class) = (short(packet, after)?, short(packet, after + 2)?);
            let extended = packet.get(after + 4).copied();
            let size = usize::from(short(packet, after + 8)?);
            offset = after + 10;
            let Some(data) = packet.get(offset..offset + size) else {
                return invalid();
            };
            // An OPT record carries the upper bits of the response code in its TTL.
            if kind == 41 && extended != Some(0) {
                return Err("dns_server_error".into());
            }
            match (class, kind) {
                (1, 1) => {
                    let Ok(address) = <[u8; 4]>::try_from(data) else {
                        return invalid();
                    };
                    if section == 0 {
                        records.push((owner, Ipv4Addr::from(address)));
                    }
                }
                (1, 28) if size != 16 => return invalid(),
                (1, 5) => {
                    let (target, consumed) = name_at(packet, offset)?;
                    if consumed != offset + size {
                        return invalid();
                    }
                    if section == 0
                        && aliases
                            .insert(owner, target.clone())
                            .is_some_and(|known| known != target)
                    {
                        return invalid();
                    }
                }
                _ => {}
            }
            offset += size;
        }
    }
    if offset != packet.len() {
        return invalid();
    }
    let mut reachable = HashSet::new();
    let mut current = labels;
    loop {
        // An alias chain that returns to a name it passed has no answer.
        if !reachable.insert(current) {
            return invalid();
        }
        match aliases.get(current) {
            Some(target) => current = target,
            None => break,
        }
    }
    let found = records
        .into_iter()
        .filter(|(owner, _)| reachable.contains(owner))
        .map(|(_, address)| address)
        .collect::<HashSet<_>>();
    if found.is_empty() {
        return Err("dns_answer_missing".into());
    }
    Ok(found)
}

/// A client that reaches `SERVER` at `address` only and opens a connection per request,
/// so every check verifies the certificate.
fn client(address: IpAddr) -> Result<Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    Ok(Client::builder()
        .https_only(true)
        .http1_only()
        .no_proxy()
        .redirect(Policy::none())
        .pool_max_idle_per_host(0)
        .timeout(Duration::from_millis(1800))
        .resolve(SERVER, SocketAddr::new(address, 443))
        .build()?)
}

async fn resolve(client: &Client, domain: &str) -> Result<HashSet<Ipv4Addr>> {
    let (labels, query) = question(domain, 0)?;
    let mut response = client
        .post(format!("https://{SERVER}/dns-query"))
        .header(ACCEPT, MEDIA)
        .header(CONTENT_TYPE, MEDIA)
        .body(query)
        .send()
        .await?;
    let media = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.split(';').next())
        .map(|value| value.trim().to_ascii_lowercase());
    if response.status() != StatusCode::OK || media.as_deref() != Some(MEDIA) {
        return Err("doh_response_rejected".into());
    }
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if body.len() + chunk.len() > MAX_DNS {
            return Err("doh_response_rejected".into());
        }
        body.extend(chunk);
    }
    answers(&body, &labels, 0)
}

/// Use the node's own address, never the floating address used by clients.
pub(crate) fn check_database(resolver: Ipv4Addr) -> Result<()> {
    let found = udp(resolver, "db.home.rajohan.no", 2)?;
    if found != HashSet::from([Ipv4Addr::new(10, 77, 60, 2)]) {
        return Err("dns_answer_unexpected".into());
    }
    Ok(())
}

fn udp(resolver: Ipv4Addr, domain: &str, seconds: u64) -> Result<HashSet<Ipv4Addr>> {
    let mut id = [0; 2];
    getrandom::fill(&mut id).map_err(|_| "random_unavailable")?;
    let id = u16::from_be_bytes(id);
    let (labels, query) = question(domain, id)?;
    let socket = UdpSocket::bind((
        if resolver.is_loopback() {
            Ipv4Addr::LOCALHOST
        } else {
            Ipv4Addr::UNSPECIFIED
        },
        0,
    ))?;
    socket.connect((resolver, 53))?;
    socket.set_read_timeout(Some(Duration::from_secs(seconds)))?;
    socket.send(&query)?;
    let mut reply = [0; 4096];
    let size = socket.recv(&mut reply)?;
    answers(&reply[..size], &labels, id)
}

/// The keepalived health check: ordinary DNS and DoH on this node, never the shared
/// address, both have to answer the internal name. Success is silent.
pub(crate) async fn check_local() -> Result<()> {
    if !udp(Ipv4Addr::LOCALHOST, INTERNAL, 1)?.contains(&INTERNAL_ADDRESS) {
        return Err("dns_answer_unexpected".into());
    }
    let client = client(Ipv4Addr::LOCALHOST.into())?;
    if !resolve(&client, INTERNAL)
        .await?
        .contains(&INTERNAL_ADDRESS)
    {
        return Err("doh_answer_unexpected".into());
    }
    Ok(())
}

/// Whether an answer for a public name is an address on the internet, not a private,
/// reserved or blocking one.
fn global(address: Ipv4Addr) -> bool {
    let [a, b, c, d] = address.octets();
    !(a == 0
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_documentation()
        || address.is_multicast()
        || a >= 240
        || (a == 100 && b & 0xC0 == 64)
        || (a == 198 && b & 0xFE == 18)
        || ((a, b, c) == (192, 0, 0) && !matches!(d, 9 | 10)))
}

/// Asks every AdGuard address for an internal, a public and a blocked name, four checks
/// at a time, and publishes the outcome for node_exporter. A failed check is a completed
/// one: the alert reads the metric, and only a failure to publish fails the run.
pub(crate) async fn publish_metrics() -> Result<()> {
    let v6 =
        |host| IpAddr::from(Ipv6Addr::new(0xfde7, 0x3c56, 0xe387, 0x10, 0, 0, 0, host));
    let endpoints = [
        ("vip4", IpAddr::from([10, 77, 10, 14])),
        ("vip6", v6(0x14)),
        ("primary", IpAddr::from(PRIMARY)),
        ("primary6", v6(0x13)),
        ("reserve", IpAddr::from(RESERVE)),
        ("reserve6", v6(0x12)),
    ];
    let mut cases = Vec::new();
    for (endpoint, address) in endpoints {
        let client = client(address)?;
        for test in ["internal", "public", "blocking"] {
            cases.push((endpoint, test, client.clone()));
        }
    }
    let mut results = futures_util::stream::iter(cases)
        .map(|(endpoint, test, client)| async move {
            let start = Instant::now();
            let success = match (test, resolve(&client, domain(test)).await) {
                ("internal", Ok(found)) => found.contains(&INTERNAL_ADDRESS),
                ("blocking", Ok(found)) => found.contains(&Ipv4Addr::UNSPECIFIED),
                (_, Ok(found)) => found.into_iter().all(global),
                (_, Err(_)) => false,
            };
            (endpoint, test, success, start.elapsed())
        })
        .buffer_unordered(4)
        .collect::<Vec<_>>()
        .await;
    results.sort();
    let mut text = String::from(
        "# HELP homelab_doh_success Certificate-verified DoH returned the required answer.\n\
         # TYPE homelab_doh_success gauge\n",
    );
    for (endpoint, test, success, _) in &results {
        writeln!(
            text,
            "homelab_doh_success{{endpoint=\"{endpoint}\",test=\"{test}\"}} {}",
            u8::from(*success)
        )?;
    }
    text.push_str(
        "# HELP homelab_doh_duration_seconds Duration of one complete DoH answer check.\n\
         # TYPE homelab_doh_duration_seconds gauge\n",
    );
    for (endpoint, test, _, duration) in &results {
        writeln!(
            text,
            "homelab_doh_duration_seconds{{endpoint=\"{endpoint}\",test=\"{test}\"}} {:.6}",
            duration.as_secs_f64()
        )?;
    }
    writeln!(
        text,
        "# HELP homelab_doh_last_run_timestamp_seconds Last completed full check batch, Unix time.\n\
         # TYPE homelab_doh_last_run_timestamp_seconds gauge\n\
         homelab_doh_last_run_timestamp_seconds {:.6}",
        SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64()
    )?;
    crate::metrics::publish_textfile(Path::new(OUTPUT), &text)
}

fn domain(test: &str) -> &'static str {
    match test {
        "internal" => INTERNAL,
        "public" => "example.com",
        _ => "doubleclick.net",
    }
}
