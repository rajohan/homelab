//! Public host keys travel over the authenticated computer channel only. The
//! Windows WebView cannot provide key material, addresses, users or SSH options.
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    net::{Ipv4Addr, Ipv6Addr},
};
use uuid::Uuid;

#[cfg(target_os = "linux")]
#[path = "ssh/access.rs"]
pub mod access;

pub const ALIASES: [&str; 12] = [
    "main",
    "pve",
    "sentinel",
    "adguard",
    "pbs",
    "mesh",
    "monitor",
    "db",
    "edge",
    "nas",
    "nextcloud",
    "ha",
];

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Host {
    pub address: Ipv4Addr,
    pub ipv6: Ipv6Addr,
    pub key: String,
}

#[derive(Deserialize, Serialize)]
#[serde(transparent)]
pub struct Hosts(pub BTreeMap<String, Host>);

impl Hosts {
    pub fn valid(&self) -> bool {
        let mut addresses = BTreeSet::new();
        let mut ipv6 = BTreeSet::new();
        let mut keys = BTreeSet::new();
        self.0.len() == ALIASES.len()
            && self.0.iter().all(|(alias, host)| {
                let [a, b, _, last] = host.address.octets();
                ALIASES.contains(&alias.as_str())
                    && (a, b) == (10, 77)
                    && !matches!(last, 0 | 255)
                    && addresses.insert(host.address)
                    && host.ipv6.is_unique_local()
                    && ipv6.insert(host.ipv6)
                    && ed25519(&host.key)
                    && keys.insert(&host.key)
            })
    }
}

pub fn ed25519(key: &str) -> bool {
    key.len() == 68
        && STANDARD.decode(key).is_ok_and(|data| {
            data.len() == 51
                && data.starts_with(b"\x00\x00\x00\x0bssh-ed25519\x00\x00\x00\x20")
                && data[19..].iter().any(|&v| v != 0)
        })
}

/// Use OpenSSH's public fingerprint format on both sides of a paired request.
pub fn fingerprint(key: &str) -> Option<String> {
    if !ed25519(key) {
        return None;
    }
    let bytes = STANDARD.decode(key).ok()?;
    Some(format!(
        "SHA256:{}",
        STANDARD_NO_PAD.encode(Sha256::digest(bytes))
    ))
}

pub fn valid_fingerprint(value: &str) -> bool {
    value.strip_prefix("SHA256:").is_some_and(|s| {
        s.len() == 43
            && STANDARD_NO_PAD
                .decode(s)
                .is_ok_and(|bytes| bytes.len() == 32)
    })
}

/// Only a locally confirmed request includes a public key. It never authorizes a login.
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    pub computer: Uuid,
    pub public_key: Option<String>,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Offer {
    pub id: Uuid,
    pub fingerprint: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Reply {
    pub computer: Uuid,
    pub hosts: Hosts,
    pub offer: Option<Offer>,
}
