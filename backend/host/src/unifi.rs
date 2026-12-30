//! Monitor's optional, receive-only UniFi syslog input. UDP sender checks
//! reduce noise but cannot authenticate an observation. Nothing here feeds a
//! decision, a firewall, or the CrowdSec log reader.
use chrono::{DateTime, Utc};
use regex::Regex;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::ErrorKind,
    net::{IpAddr, Ipv4Addr, UdpSocket},
    sync::LazyLock,
    time::{Duration, Instant},
};

const GATEWAY: Ipv4Addr = Ipv4Addr::new(10, 77, 20, 1);
const MAX_PACKET: usize = 8192;
const INTERVAL: Duration = Duration::from_secs(300);

/// Keep CEF values with spaces together. Escaped equals signs cannot start a
/// field. Ignore the free-text message and everything following it.
fn fields(extension: &str) -> Option<HashMap<&str, &str>> {
    static KEYS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?:^| )[a-zA-Z][a-zA-Z0-9_.-]{0,63}=").unwrap());
    let mut result = HashMap::new();
    let mut keys = KEYS.find_iter(extension).peekable();
    while let Some(field) = keys.next() {
        let key = field.as_str().trim_start().strip_suffix('=')?;
        if key == "msg" {
            break;
        }
        let end = keys.peek().map_or(extension.len(), |next| next.start());
        let value = extension[field.end()..end].trim_end();
        if result.len() >= 128 || result.insert(key, value).is_some() {
            return None;
        }
    }
    Some(result)
}

enum Event {
    Other,
    Threat(Value),
}

/// Accept only the fixed Network header. Neither a device name nor a message
/// inside another CEF record can select a different event type.
fn event(packet: &[u8], now: DateTime<Utc>) -> Option<Event> {
    if packet.len() > MAX_PACKET {
        return None;
    }
    let line = std::str::from_utf8(packet)
        .ok()?
        .trim_end_matches(['\n', '\r', '\0']);
    let (syslog, cef) = line.split_once("CEF:")?;
    if syslog.len() > 256 || line.chars().any(char::is_control) {
        return None;
    }
    let mut header = cef
        .strip_prefix("0|Ubiquiti|UniFi Network|")?
        .splitn(5, '|');
    let version = header.next()?;
    if version.is_empty() || !version.bytes().all(|n| n.is_ascii_digit() || n == b'.') {
        return None;
    }
    let _class = header.next()?.parse::<u32>().ok()?;
    let name = header.next()?;
    let severity = header.next()?.parse::<u8>().ok().filter(|n| *n <= 10)?;
    let extension = header.next()?;
    if !matches!(name, "Threat Detected" | "Threat Detected and Blocked") {
        return Some(Event::Other);
    }
    let fields = fields(extension)?;
    let get = |key| fields.get(key).copied();
    if get("UNIFIcategory")? != "Security" || get("UNIFIpolicyType")? != "IDS/IPS" {
        return None;
    }
    match get("UNIFIdirection")?.to_ascii_lowercase().as_str() {
        "incoming" | "inbound" => (),
        "outgoing" | "outbound" | "internal" | "local" => return Some(Event::Other),
        _ => return None,
    }
    let at = get("UNIFIutcTime")?.parse::<DateTime<Utc>>().ok()?;
    if !(-60..=900).contains(&(now - at).num_seconds()) {
        return None;
    }
    let client = get("src")?.parse::<IpAddr>().ok()?.to_canonical();
    let public = match client {
        IpAddr::V4(ip) => crate::local::public_ipv4(ip),
        IpAddr::V6(ip) => {
            (ip.segments()[0] & 0xe000) == 0x2000 && ip.segments()[..2] != [0x2001, 0xdb8]
        }
    };
    if !public {
        return None;
    }
    let country = get("UNIFIsrcRegion").filter(|v| {
        v.len() == 2 && v.bytes().all(|n| n.is_ascii_uppercase()) && *v != "ZZ"
    });
    let action = match (name, get("act")) {
        ("Threat Detected", Some("allowed" | "allow")) => "allowed",
        (_, Some("blocked" | "block" | "drop" | "dropped" | "deny" | "denied")) => {
            "blocked"
        }
        ("Threat Detected and Blocked", None) => "blocked",
        _ => "unknown",
    };
    // Classify common signatures without retaining operator names or any
    // untrusted text. The numeric signature ID is available for other cases.
    let label = get("UNIFIipsSignature")
        .unwrap_or_default()
        .to_ascii_lowercase();
    let signal = if label.contains("cins") {
        "cins"
    } else if label.contains("dshield") {
        "dshield"
    } else if label.contains("zmap") {
        "zmap"
    } else if label.starts_with("et scan ") {
        "scan"
    } else {
        "other"
    };
    let count = |key| get(key)?.parse::<u32>().ok();
    let packets = count("UNIFItotalPackets").filter(|n| *n > 0);
    let replies =
        count("UNIFIpacketsReceived").filter(|n| packets.is_none_or(|p| *n <= p));
    let protocol =
        get("proto").filter(|s| matches!(*s, "TCP" | "UDP" | "ICMP" | "ICMPv6"));
    let port = get("dpt")
        .and_then(|s| s.parse::<u16>().ok())
        .filter(|n| *n > 0);
    Some(Event::Threat(json!({
        "kind": "unifiThreat", "at": at, "client": client, "country": country,
        "action": action, "signal": signal, "signature": count("UNIFIipsSignatureId"),
        "severity": severity, "protocol": protocol, "port": port,
        "packets": packets, "replies": replies,
    })))
}

pub(crate) fn listen() -> crate::Result<()> {
    let socket = UdpSocket::bind(crate::maintenance::UNIFI_LISTENER)?;
    socket.set_read_timeout(Some(Duration::from_secs(10)))?;
    // The extra byte makes a truncated datagram distinguishable from a full one.
    let mut packet = [0; MAX_PACKET + 1];
    let mut next = Instant::now();
    let mut last_cef = None;
    let mut incomplete = false;
    // Share Alloy's 20 lines/second budget with other Monitor services.
    // Allow a short burst, then replenish one slot per second.
    let mut since = Instant::now();
    let mut remaining = 10;
    loop {
        if Instant::now() >= next {
            println!(
                "{}",
                json!({"kind":"unifiReceiver","lastCef":last_cef,"incomplete":incomplete})
            );
            next = Instant::now() + INTERVAL;
            incomplete = false;
        }
        let (len, peer) = match socket.recv_from(&mut packet) {
            Ok(value) => value,
            Err(error)
                if matches!(
                    error.kind(),
                    ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if peer.ip() != GATEWAY {
            continue;
        }
        let now = Utc::now();
        let Some(record) = event(&packet[..len], now) else {
            incomplete = true;
            continue;
        };
        last_cef = Some(now);
        if let Event::Threat(threat) = record {
            let elapsed = since.elapsed().as_secs();
            remaining = (remaining + elapsed).min(10);
            since += Duration::from_secs(elapsed);
            if remaining == 0 {
                incomplete = true;
                continue;
            }
            println!("{threat}");
            remaining -= 1;
        }
    }
}
