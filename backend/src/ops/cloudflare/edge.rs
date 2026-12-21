//! Render only the public CIDR block of each bundled Edge document. An
//! unexpected layout must be reviewed before it can be an automatic proposal.
use super::{Error, ranges};
use serde_json::Value;
use std::collections::BTreeSet;

const TRUST: &str = "backend/host/files/all/etc/homelab-edge/traefik.yml";
const ACCESS: &str = "backend/host/files/edge/etc/homelab-edge/dynamic/edge-sources.yml";
const TRAEFIK: &str =
    include_str!("../../../host/files/all/etc/homelab-edge/traefik.yml");
const SOURCES: &str =
    include_str!("../../../host/files/edge/etc/homelab-edge/dynamic/edge-sources.yml");

pub(super) struct Change {
    pub path: &'static str,
    pub before: &'static str,
    pub after: String,
}

fn layout() -> Error {
    Error::precondition("Review the bundled Edge range lists and private exceptions.")
}

fn render(path: &str, values: &[&str]) -> String {
    if path == TRUST {
        values
            .iter()
            .map(|s| format!("          \"{s}\""))
            .collect::<Vec<_>>()
            .join(",\n")
    } else {
        values
            .iter()
            .map(|s| format!("        - {s}"))
            .collect::<Vec<_>>()
            .join("\n")
    }
}

pub(super) fn plan(desired: &[String]) -> Result<Vec<Change>, Error> {
    let trusted: Value = serde_json::from_str(TRAEFIK).map_err(|_| layout())?;
    let sources: Value = serde_saphyr::from_str(SOURCES).map_err(|_| layout())?;
    let mut changes = Vec::new();
    let target: Vec<_> = desired.iter().map(String::as_str).collect();
    let expected: BTreeSet<_> = target.iter().copied().collect();
    for (path, before, field) in [
        (
            TRUST,
            TRAEFIK,
            trusted.pointer("/entryPoints/websecure/forwardedHeaders/trustedIPs"),
        ),
        (
            ACCESS,
            SOURCES,
            sources.pointer("/http/middlewares/edge-sources/ipAllowList/sourceRange"),
        ),
    ] {
        let mut public = Vec::new();
        let mut local = 0;
        for item in field.and_then(Value::as_array).ok_or_else(layout)? {
            let raw = item.as_str().ok_or_else(layout)?;
            let net = ranges::network(raw)?;
            if ranges::public(net) {
                public.push(raw);
            } else if path == ACCESS
                && public.is_empty()
                && match net {
                    ipnet::IpNet::V4(n) => {
                        n.addr().is_loopback() || n.addr().is_private()
                    }
                    ipnet::IpNet::V6(n) => {
                        n.addr().is_loopback() || n.addr().is_unique_local()
                    }
                }
            {
                local += 1;
            } else {
                return Err(layout());
            }
        }
        let current: BTreeSet<_> = public.iter().copied().collect();
        if public.is_empty()
            || current.len() != public.len()
            || path == ACCESS && local == 0
        {
            return Err(layout());
        }
        if current != expected {
            let old = render(path, &public);
            if before.matches(&old).count() != 1 {
                return Err(layout());
            }
            let after = before.replacen(&old, &render(path, &target), 1);
            changes.push(Change {
                path,
                before,
                after,
            });
        }
    }
    Ok(changes)
}
