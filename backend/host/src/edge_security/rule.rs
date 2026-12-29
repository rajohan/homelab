//! The one Traefik route file that can refuse a request for this feature.
//!
//! Traefik watches its dynamic directory, so the routes exist exactly as long as the
//! file does: without the file nothing here can refuse anything, whatever CrowdSec or
//! the saved state say. The file holds one route for the addresses Edge blocked itself
//! and, when the operator confirmed external lists, a second one for the addresses on
//! them. Both answer only the selected public names, and never an administration path
//! that a private route of the app answers. They refuse everything they answer, so an
//! address they do not name falls through to the app's own routes and their unchanged
//! source limits and sign-in.
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// As Traefik names the routes in its access log.
pub(super) const ROUTER: &str = "homelab-security-block@file";
pub(super) const LIST_ROUTER: &str = "homelab-security-list@file";
/// The route that logs Auth's answer to each sign-in. It is a host file, not part of
/// the block route, and nothing is ever refused on it.
pub(super) const SIGNIN_ROUTER: &str = "homelab-auth-signin@file";
pub(super) const MARK: &str = "x-homelab-security";
pub(super) const BLOCKED: &str = "blocked";
pub(super) const LISTED: &str = "listed";
pub(super) const PROBE: &str = "x-homelab-security-probe";
pub(super) const LIST_PROBE: &str = "x-homelab-security-list-probe";
/// How the rule opens the probe value and a name, which is how a route file is asked
/// for its own.
const PROBED: &str = "Header(`X-Homelab-Security-Probe`, `";
const NAMED: &str = "Host(`";
/// The paths the private administration routes of the public apps own.
const ADMINISTRATION: &str = r"(?i)^/(?:[^/?]+/)*(?:admin|dashboard)(?:[/?].*)?$";

/// Only what cannot end a backtick-quoted rule value or widen a pattern.
pub(super) fn host(name: &str) -> bool {
    (1..=253).contains(&name.len())
        && name.split('.').count() >= 2
        && name.split('.').all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

/// A logged `Host` value as the name Traefik routes it by: without a port, without the
/// one trailing dot Traefik accepts on a name, and in lower case.
pub(super) fn name(logged: &str) -> String {
    let name = match logged.rsplit_once(':') {
        Some((name, port)) if port.bytes().all(|b| b.is_ascii_digit()) => name,
        _ => logged,
    };
    name.strip_suffix('.').unwrap_or(name).to_ascii_lowercase()
}

pub(super) fn nonce(text: &str) -> bool {
    text.len() == 32 && text.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The names a route file covers, as far as they can be read, and its probe value,
/// to ask Traefik about a file that no record names.
pub(super) fn loaded(document: &str) -> Option<(Vec<String>, String)> {
    let value = document.split_once(PROBED)?.1.get(..32)?;
    let names = document
        .split(NAMED)
        .skip(1)
        .filter_map(|rest| rest.split_once('`'))
        .map(|(name, _)| name.to_owned())
        .filter(|name| host(name))
        .collect::<Vec<_>>();
    nonce(value).then(|| (names, value.to_owned()))
}

/// The names among `hosts` that have a private route for their administration paths in
/// Traefik's route file. Only there is such a path left to that route. On any other
/// name a path with `admin` in it is an ordinary page of the app, which a blocked
/// client must not keep.
pub(super) fn guarded(routes: &str, hosts: &[String]) -> Vec<String> {
    hosts
        .iter()
        .filter(|name| {
            routes.contains(&format!(
                "{NAMED}{name}`) && PathRegexp(`{ADMINISTRATION}`)"
            ))
        })
        .cloned()
        .collect()
}

/// What a route answers: every path of a selected name, except the administration
/// paths of the names that have a private route for them.
fn scope(hosts: &[String], guarded: &[String]) -> String {
    let names = |kept: bool| {
        hosts
            .iter()
            .filter(|name| guarded.contains(name) == kept)
            .map(|name| format!("{NAMED}{name}`)"))
            .collect::<Vec<_>>()
            .join(" || ")
    };
    let (with, without) = (names(true), names(false));
    if without.is_empty() {
        format!("({with}) && !PathRegexp(`{ADMINISTRATION}`)")
    } else if with.is_empty() {
        format!("({without})")
    } else {
        format!("((({with}) && !PathRegexp(`{ADMINISTRATION}`)) || {without})")
    }
}

/// Every way the last entry of `X-Forwarded-For` can write a blocked address, so a
/// block meets the address a detection counted however the proxy writes it. An IPv4
/// address has one writing, which a proxy on an IPv6 socket can put `::ffff:` before.
/// An IPv6 address has its eight groups with or without leading zeros, and `::` in the
/// place of any run of its zero groups; the pattern is matched without regard to case.
fn forwarded(ip: IpAddr) -> String {
    let IpAddr::V6(ip) = ip else {
        return format!("(?:::ffff:)?{}", ip.to_string().replace('.', r"\."));
    };
    let groups = ip.segments();
    let written = |groups: &[u16]| {
        let digits = |group: &u16| match format!("{group:x}") {
            digits if digits.len() == 4 => digits,
            digits => format!("0{{0,{}}}{digits}", 4 - digits.len()),
        };
        groups.iter().map(digits).collect::<Vec<_>>().join(":")
    };
    let mut forms = vec![written(&groups)];
    for from in 0..groups.len() {
        for to in from..groups.len() {
            if groups[from..=to].iter().all(|group| *group == 0) {
                forms.push(format!(
                    "{}::{}",
                    written(&groups[..from]),
                    written(&groups[to + 1..])
                ));
            }
        }
    }
    forms.join("|")
}

/// A request is refused when it is for a selected name, is not an administration path
/// with a private route of its own, and comes from a named address. An address is
/// matched as the connecting peer, and as the last entry of `X-Forwarded-For`; Traefik
/// has already removed that header from every peer that is not a trusted proxy, so a
/// client cannot name itself or another. The last alternative answers only Edge itself
/// and proves which file is loaded.
fn expression(
    hosts: &[String],
    guarded: &[String],
    blocked: &[IpAddr],
    nonce: &str,
) -> String {
    let mut clients = blocked
        .iter()
        .map(|ip| format!("ClientIP(`{ip}`)"))
        .collect::<Vec<_>>();
    if !blocked.is_empty() {
        let forwarded = blocked
            .iter()
            .map(|ip| forwarded(*ip))
            .collect::<Vec<_>>()
            .join("|");
        clients.push(format!(
            r"HeaderRegexp(`X-Forwarded-For`, `(?i)(?:^|,)\s*(?:{forwarded})\s*$`)"
        ));
    }
    clients.push(format!(
        "((ClientIP(`127.0.0.1`) || ClientIP(`::1`)) && {PROBED}{nonce}`))"
    ));
    format!("{} && ({})", scope(hosts, guarded), clients.join(" || "))
}

/// A prefix tree of `ClientIP` matchers over sorted, distinct addresses of one family,
/// which share their first `depth` bits. A request follows one branch of it, sixteen
/// comparisons a level, where a flat list would compare it with every address.
fn tree(out: &mut String, items: &[u128], width: u32, mut depth: u32) {
    let text = |bits: u128| match width {
        32 => Ipv4Addr::from(bits as u32).to_string(),
        _ => Ipv6Addr::from(bits).to_string(),
    };
    let [first, .., last] = items else {
        out.push_str(&format!("ClientIP(`{}`)", text(items[0])));
        return;
    };
    // Distinct addresses differ somewhere, so this ends before the last bits.
    while first >> (width - depth - 4) == last >> (width - depth - 4) {
        depth += 4;
    }
    let shift = width - depth - 4;
    if depth > 0 {
        let network = first >> (width - depth) << (width - depth);
        out.push_str(&format!("(ClientIP(`{}/{depth}`) && (", text(network)));
    }
    let mut rest = items;
    while let Some(head) = rest.first() {
        let branch = head >> shift;
        let (same, others) =
            rest.split_at(rest.partition_point(|item| item >> shift == branch));
        if rest.len() < items.len() {
            out.push_str(" || ");
        }
        tree(out, same, width, depth + 4);
        rest = others;
    }
    if depth > 0 {
        out.push_str("))");
    }
}

/// The addresses of an external list are matched like a blocked one: as the connecting
/// peer, through the tree, and as the last entry of `X-Forwarded-For`, through one
/// pattern that names them all. Its own probe value shows that Traefik loaded this
/// route too, which the probe of the block route cannot show.
fn listing(
    hosts: &[String],
    guarded: &[String],
    listed: &[IpAddr],
    nonce: &str,
) -> String {
    let mut clients = String::new();
    let (mut four, mut six) = (Vec::new(), Vec::new());
    for ip in listed {
        match ip {
            IpAddr::V4(ip) => four.push(u128::from(u32::from(*ip))),
            IpAddr::V6(ip) => six.push(u128::from(*ip)),
        }
    }
    for (family, width) in [(&mut four, 32), (&mut six, 128)] {
        family.sort_unstable();
        family.dedup();
        if !family.is_empty() {
            tree(&mut clients, family, width, 0);
            clients.push_str(" || ");
        }
    }
    let mut forwarded = listed
        .iter()
        .map(|ip| ip.to_string().replace('.', r"\."))
        .collect::<Vec<_>>();
    forwarded.sort_unstable();
    forwarded.dedup();
    format!(
        "{} && ({clients}HeaderRegexp(`X-Forwarded-For`, `(?i)(?:^|,)\\s*(?:{})\\s*$`) || ((ClientIP(`127.0.0.1`) || ClientIP(`::1`)) && Header(`X-Homelab-Security-List-Probe`, `{nonce}`)))",
        scope(hosts, guarded),
        forwarded.join("|")
    )
}

fn router(rule: String, priority: u32, mark: &str) -> Value {
    json!({
        "entryPoints": ["websecure"],
        "rule": rule,
        "priority": priority,
        "service": "homelab-security-none",
        "middlewares": [mark, "homelab-security-reject"],
        "tls": {},
        "observability": {"accessLogs": true, "metrics": true},
    })
}

fn mark(value: &str) -> Value {
    json!({"headers": {"customResponseHeaders": {"X-Homelab-Security": value}}})
}

/// The whole file. JSON is YAML, and a serializer cannot produce a file Traefik fails
/// to read, which would keep the previous routes of every file in the directory. The
/// list route exists only while it names an address, and it answers after the block
/// route, so a refusal is counted for the block when an address is on both.
pub(super) fn document(
    (hosts, guarded): (&[String], &[String]),
    blocked: &[IpAddr],
    listed: &[IpAddr],
    nonce: &str,
) -> String {
    let mut routers = Map::new();
    let mut middlewares = Map::new();
    routers.insert(
        "homelab-security-block".into(),
        router(
            expression(hosts, guarded, blocked, nonce),
            100_000,
            "homelab-security-mark",
        ),
    );
    middlewares.insert("homelab-security-mark".into(), mark(BLOCKED));
    if !listed.is_empty() {
        routers.insert(
            "homelab-security-list".into(),
            router(
                listing(hosts, guarded, listed, nonce),
                99_999,
                "homelab-security-mark-list",
            ),
        );
        middlewares.insert("homelab-security-mark-list".into(), mark(LISTED));
    }
    // Nothing connects from this documentation address, so every request a route
    // matches is refused.
    middlewares.insert(
        "homelab-security-reject".into(),
        json!({"ipAllowList": {"sourceRange": ["192.0.2.255/32"], "rejectStatusCode": 403}}),
    );
    let document = json!({
        "http": {
            "routers": routers,
            "middlewares": middlewares,
            // Traefik leaves a route to one of its internal services out of the access
            // log, and the refusals are counted from that log. The middleware above
            // answers first, so nothing is ever sent to this closed loopback port.
            "services": {
                "homelab-security-none": {
                    "loadBalancer": {"servers": [{"url": "http://127.0.0.1:9"}]},
                },
            },
        },
    });
    format!("{document:#}\n")
}

/// The fingerprint a record keeps of a route file or of a list of addresses.
pub(super) fn digest(data: &[u8]) -> String {
    hex::encode(Sha256::digest(data))
}

pub(super) fn digest_of(addresses: &[IpAddr]) -> String {
    let mut hash = Sha256::new();
    for ip in addresses {
        hash.update(ip.to_string().as_bytes());
        hash.update(b"\n");
    }
    hex::encode(hash.finalize())
}
