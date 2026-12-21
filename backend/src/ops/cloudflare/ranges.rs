//! Parse both upstream publications independently. Only canonical, public
//! networks can cross the boundary into notifications or a Mira event.
use super::{Error, http};
use ipnet::IpNet;
use serde::Deserialize;
use std::{collections::BTreeSet, sync::LazyLock};

const V4: &str = "https://www.cloudflare.com/ips-v4/";
const V6: &str = "https://www.cloudflare.com/ips-v6/";
const API: &str = "https://api.cloudflare.com/client/v4/ips";

#[derive(Deserialize)]
struct Response {
    success: bool,
    errors: Vec<serde_json::Value>,
    result: Lists,
}
#[derive(Deserialize)]
struct Lists {
    ipv4_cidrs: Vec<String>,
    ipv6_cidrs: Vec<String>,
}

fn invalid() -> Error {
    Error::precondition(
        "Cloudflare returned incomplete, invalid or conflicting IP ranges.",
    )
}

pub(super) fn network(raw: &str) -> Result<IpNet, Error> {
    let net: IpNet = raw.parse().map_err(|_| invalid())?;
    if net.addr() != net.network() || net.to_string() != raw {
        return Err(invalid());
    }
    Ok(net)
}

// Check the entire proposed network. A public first address alone could
// hide a private subnet inside a larger prefix.
pub(super) fn public(net: IpNet) -> bool {
    static EXCLUDED: LazyLock<Vec<IpNet>> = LazyLock::new(|| {
        [
            "0.0.0.0/8",
            "10.0.0.0/8",
            "100.64.0.0/10",
            "127.0.0.0/8",
            "169.254.0.0/16",
            "172.16.0.0/12",
            "192.0.0.0/24",
            "192.0.2.0/24",
            "192.88.99.0/24",
            "192.168.0.0/16",
            "198.18.0.0/15",
            "198.51.100.0/24",
            "203.0.113.0/24",
            "224.0.0.0/3",
            "2001:db8::/32",
            "2002::/16",
            "3fff::/20",
        ]
        .map(|s| s.parse().expect("static reserved network"))
        .into()
    });
    let unicast = match net {
        IpNet::V4(n) => n.prefix_len() >= 8,
        IpNet::V6(n) => {
            n.prefix_len() >= 16 && (0x2000..0x4000).contains(&n.addr().segments()[0])
        }
    };
    unicast
        && !EXCLUDED
            .iter()
            .any(|other| other.contains(&net) || net.contains(other))
}

fn verified(text: &str, api: &[String], ipv4: bool) -> Result<Vec<String>, Error> {
    let mut ranges = BTreeSet::new();
    for line in text.lines() {
        let net = network(line)?;
        if ipv4 != net.addr().is_ipv4()
            || !public(net)
            || ranges.len() >= 64
            || !ranges.insert(line)
        {
            return Err(invalid());
        }
    }
    if ranges.is_empty()
        || ranges.len() != api.len()
        || ranges != api.iter().map(String::as_str).collect()
    {
        return Err(invalid());
    }
    Ok(text.lines().map(String::from).collect())
}

async fn read(url: &str) -> Result<String, Error> {
    let response = http::client()?
        .get(url)
        .send()
        .await
        .map_err(|_| http::failed())?;
    if response.status() != reqwest::StatusCode::OK {
        return Err(http::failed());
    }
    String::from_utf8(http::body(response, 16384).await?).map_err(|_| invalid())
}

pub(super) async fn published() -> Result<Vec<String>, Error> {
    let (v4, v6, api) = tokio::try_join!(read(V4), read(V6), read(API))?;
    let response: Response = serde_json::from_str(&api).map_err(|_| invalid())?;
    if !response.success || !response.errors.is_empty() {
        return Err(invalid());
    }
    let mut ranges = verified(&v4, &response.result.ipv4_cidrs, true)?;
    ranges.extend(verified(&v6, &response.result.ipv6_cidrs, false)?);
    Ok(ranges)
}
