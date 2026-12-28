//! Pin the local machine and its existing Nord registration. Nicknames, connection
//! status, peer order and session keys can change without changing an access grant.
use super::{Fault, Outcome};
use crate::digest::bytes_hash;
use std::{collections::BTreeSet, fs, net::Ipv4Addr};

const FORMAT: Fault = Fault("Unexpected NordVPN identity or permissions");

pub(super) fn field<'a>(text: &'a str, label: &str) -> Outcome<&'a str> {
    let mut values = text.lines().filter_map(|line| line.strip_prefix(label));
    match (values.next(), values.next()) {
        (Some(value), None) if !value.trim().is_empty() => Ok(value.trim()),
        _ => Err(FORMAT),
    }
}

pub(super) fn machine() -> Outcome<String> {
    let id = fs::read_to_string("/etc/machine-id")?;
    let id = id.trim();
    let name = fs::read_to_string("/proc/sys/kernel/hostname")?;
    if id.len() != 32 || !id.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(FORMAT);
    }
    Ok(bytes_hash(format!("{id}\n{}", name.trim_end()).as_bytes()))
}

pub(super) fn account(text: &str) -> Outcome<String> {
    let address = field(text, "Email address: ")?;
    if !address.contains('@') {
        return Err(FORMAT);
    }
    Ok(bytes_hash(address.as_bytes()))
}

fn device(text: &str) -> Outcome<(&str, Ipv4Addr)> {
    let host = field(text, "Hostname: ")?;
    let ip = field(text, "IP: ")?
        .parse::<Ipv4Addr>()
        .map_err(|_| FORMAT)?;
    if !host.ends_with(".nord") || !matches!(ip.octets(), [100, 64..=127, _, _]) {
        return Err(FORMAT);
    }
    Ok((host, ip))
}

pub(super) fn gateway(text: &str) -> Outcome<String> {
    let (own, peers) = text
        .strip_prefix("This device:\n")
        .and_then(|v| v.split_once("\n\nLocal Peers:\n"))
        .ok_or(FORMAT)?;
    let (local, external) = peers.split_once("\nExternal Peers:\n").ok_or(FORMAT)?;
    let mut grants = BTreeSet::new();
    let mut routes_lan = false;
    for (external, list) in [(false, local), (true, external)] {
        if list.trim() == "[no peers]" {
            continue;
        }
        for peer in list.trim().split("\n\n") {
            let allows = |label| match field(peer, label)? {
                "enabled" => Ok(true),
                "disabled" => Ok(false),
                _ => Err(FORMAT),
            };
            let routing = allows("Allow Routing: ")?;
            let lan = allows("Allow Local Network Access: ")?;
            routes_lan |= routing && lan;
            let permissions = [
                allows("Allow Incoming Traffic: ")?,
                routing,
                lan,
                allows("Allow Sending Files: ")?,
                allows("Accept Fileshare Automatically: ")?,
            ];
            if !grants.insert((external, device(peer)?, permissions)) {
                return Err(FORMAT);
            }
        }
    }
    if !routes_lan {
        return Err(Fault("No Meshnet client can route to the LAN"));
    }
    Ok(bytes_hash(&serde_json::to_vec(&(device(own)?, grants))?))
}
