//! Which client a log line or an alert names, and which addresses a block may never name.
use serde::Serialize;
use std::net::{IpAddr, Ipv6Addr};

/// A network as 128 bits. IPv4 lives in the IPv4-mapped range, so one comparison serves
/// both families.
#[derive(Clone, Copy)]
pub(super) struct Net {
    bits: u128,
    prefix: u32,
}

fn bits(ip: IpAddr) -> u128 {
    match ip {
        IpAddr::V4(ip) => u128::from(ip.to_ipv6_mapped()),
        IpAddr::V6(ip) => u128::from(ip),
    }
}

impl Net {
    pub(super) fn parse(text: &str) -> Option<Self> {
        let (address, prefix) = match text.split_once('/') {
            Some((address, prefix)) => (address, Some(prefix.parse::<u32>().ok()?)),
            None => (text, None),
        };
        let ip = address.parse::<IpAddr>().ok()?;
        let (width, offset) = if ip.is_ipv4() { (32, 96) } else { (128, 0) };
        let prefix = prefix.unwrap_or(width);
        (prefix <= width).then(|| Self {
            bits: bits(ip),
            prefix: prefix + offset,
        })
    }

    /// The network of this many leading bits around an IPv6 address.
    pub(super) fn around(ip: Ipv6Addr, prefix: u32) -> Self {
        Self {
            bits: u128::from(ip),
            prefix,
        }
    }

    pub(super) fn holds(self, ip: IpAddr) -> bool {
        self.prefix == 0 || (bits(ip) ^ self.bits) >> (128 - self.prefix) == 0
    }

    /// The one address of a network that holds no other.
    pub(super) fn only(self) -> Option<IpAddr> {
        (self.prefix == 128).then(|| IpAddr::V6(Ipv6Addr::from(self.bits)).to_canonical())
    }

    /// The network as text, when it is the /64 of an IPv6 address: the size Edge's
    /// detections count an IPv6 client by.
    pub(super) fn sixty_four(self) -> Option<String> {
        let network = Ipv6Addr::from(self.bits & !u128::from(u64::MAX));
        (self.prefix == 64 && network.to_ipv4_mapped().is_none())
            .then(|| format!("{network}/64"))
    }
}

/// Why an address is never blocked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Shield {
    /// Loopback, private, carrier-shared, link-local and unique-local addresses: the
    /// homelab's own networks, the Mesh gateway and Edge's containers among them.
    Internal,
    /// A proxy Traefik trusts to name the client. Blocking it would block everyone behind it.
    Intermediary,
    /// The homelab's own public addresses.
    Own,
    /// Not the address of one client: unspecified, multicast, broadcast, or set aside
    /// for protocols, translation and measurements.
    Unroutable,
}

const INTERNAL: [&str; 9] = [
    "127.0.0.0/8",
    "10.0.0.0/8",
    "172.16.0.0/12",
    "192.168.0.0/16",
    "100.64.0.0/10",
    "169.254.0.0/16",
    "::1/128",
    "fc00::/7",
    "fe80::/10",
];
/// The ranges set aside for documentation are not among them: nobody is reached from
/// them, and blocking one of them locks nobody out.
const UNROUTABLE: [&str; 7] = [
    "0.0.0.0/8",
    "192.0.0.0/24",
    "198.18.0.0/15",
    "224.0.0.0/3",
    "::/128",
    "64:ff9b::/96",
    "ff00::/8",
];

/// The addresses a block may not name, as they are known right now.
pub(super) struct Shields {
    pub(super) proxies: Vec<Net>,
    pub(super) own: Vec<Net>,
}

fn within(ip: IpAddr, nets: &[&str]) -> bool {
    nets.iter()
        .filter_map(|net| Net::parse(net))
        .any(|net| net.holds(ip))
}

pub(super) fn internal(ip: IpAddr) -> bool {
    within(ip, &INTERNAL)
}

impl Shields {
    /// A fingerprint of the two lists that can change: the trusted proxies and the
    /// homelab's own addresses.
    pub(super) fn digest(&self) -> String {
        let mut text = String::new();
        for (kind, nets) in [("proxy", &self.proxies), ("own", &self.own)] {
            for net in nets {
                text.push_str(&format!("{kind} {:x}/{}\n", net.bits, net.prefix));
            }
        }
        super::rule::digest(text.as_bytes())
    }

    pub(super) fn of(&self, ip: IpAddr) -> Option<Shield> {
        if internal(ip) {
            Some(Shield::Internal)
        } else if within(ip, &UNROUTABLE) {
            Some(Shield::Unroutable)
        } else if self.proxies.iter().any(|net| net.holds(ip)) {
            Some(Shield::Intermediary)
        } else if self.own.iter().any(|net| net.holds(ip)) {
            Some(Shield::Own)
        } else {
            None
        }
    }
}

/// The client Traefik logged. Behind a trusted proxy the field holds the whole
/// `X-Forwarded-For` list, whose last entry is the address that reached the proxy; from
/// any other peer Traefik drops the header first, so the field is the peer itself. Text
/// that is not one plain address names nobody.
pub(super) fn client(text: &str) -> Option<IpAddr> {
    let last = text.rsplit(',').next()?.trim();
    Some(last.parse::<IpAddr>().ok()?.to_canonical())
}

/// One plain address as an operator or an alert gives it.
pub(super) fn single(text: &str) -> Option<IpAddr> {
    (!text.contains(',')).then(|| client(text)).flatten()
}
