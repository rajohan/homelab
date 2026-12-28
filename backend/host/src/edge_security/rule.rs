//! The one Traefik route that can refuse a request for this feature.
//!
//! Traefik watches its dynamic directory, so the route exists exactly as long as the
//! file does: without the file nothing here can refuse anything, whatever CrowdSec or
//! the saved state say. The route answers only the selected public names and never an
//! administration path, and it refuses everything it answers, so an address it does not
//! name falls through to the app's own routes and their unchanged source limits and
//! sign-in.
use serde_json::json;
use std::net::IpAddr;

/// As Traefik names the route in its access log.
pub(super) const ROUTER: &str = "homelab-security-block@file";
pub(super) const MARK: &str = "x-homelab-security";
pub(super) const BLOCKED: &str = "blocked";
pub(super) const PROBE: &str = "x-homelab-security-probe";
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

/// A request is refused when it is for a selected name, is not an administration path,
/// and comes from a named address. An address is matched as the connecting peer, and as
/// the last entry of `X-Forwarded-For`; Traefik has already removed that header from
/// every peer that is not a trusted proxy, so a client cannot name itself or another.
/// The last alternative answers only Edge itself and proves which file is loaded.
fn expression(hosts: &[String], blocked: &[IpAddr], nonce: &str) -> String {
    let names = hosts
        .iter()
        .map(|name| format!("{NAMED}{name}`)"))
        .collect::<Vec<_>>()
        .join(" || ");
    let mut clients = blocked
        .iter()
        .map(|ip| format!("ClientIP(`{ip}`)"))
        .collect::<Vec<_>>();
    if !blocked.is_empty() {
        let forwarded = blocked
            .iter()
            .map(|ip| ip.to_string().replace('.', r"\."))
            .collect::<Vec<_>>()
            .join("|");
        clients.push(format!(
            r"HeaderRegexp(`X-Forwarded-For`, `(?i)(?:^|,)\s*(?:{forwarded})\s*$`)"
        ));
    }
    clients.push(format!(
        "((ClientIP(`127.0.0.1`) || ClientIP(`::1`)) && {PROBED}{nonce}`))"
    ));
    format!(
        "({names}) && !PathRegexp(`{ADMINISTRATION}`) && ({})",
        clients.join(" || ")
    )
}

/// The whole file. JSON is YAML, and a serializer cannot produce a file Traefik fails
/// to read, which would keep the previous routes of every file in the directory.
pub(super) fn document(hosts: &[String], blocked: &[IpAddr], nonce: &str) -> String {
    let document = json!({
        "http": {
            "routers": {
                "homelab-security-block": {
                    "entryPoints": ["websecure"],
                    "rule": expression(hosts, blocked, nonce),
                    "priority": 100_000,
                    "service": "homelab-security-none",
                    "middlewares": ["homelab-security-mark", "homelab-security-reject"],
                    "tls": {},
                    "observability": {"accessLogs": true, "metrics": true},
                },
            },
            "middlewares": {
                "homelab-security-mark": {
                    "headers": {"customResponseHeaders": {"X-Homelab-Security": BLOCKED}},
                },
                // Nothing connects from this documentation address, so every request
                // the route matches is refused.
                "homelab-security-reject": {
                    "ipAllowList": {"sourceRange": ["192.0.2.255/32"], "rejectStatusCode": 403},
                },
            },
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
