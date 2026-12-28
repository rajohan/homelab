//! Edge's part of the security feature. CrowdSec detects from Traefik's access log; this
//! module decides, and it is the only thing that can refuse a request for the feature.
//!
//! It refuses through one generated Traefik route file. Observe means the file does not
//! exist, so no record of any kind can refuse a request in Observe. Block writes the
//! file for selected public names and single addresses with an expiry. A guard that
//! depends on nothing else removes the file when a trial is not confirmed, Edge
//! restarts, the agent or the dashboard goes quiet, or the file and the saved state
//! disagree. `edge-security off` removes it from the console without CrowdSec, the
//! dashboard, Auth, Main or the network.
mod address;
mod control;
mod detect;
mod engine;
mod probe;
mod report;
mod rule;
mod state;
mod traffic;

use address::{Net, Shields};
use chrono::{DateTime, TimeDelta, Utc};
use serde::Deserialize;
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    path::PathBuf,
    time::{Duration, Instant},
};

/// A fixed code. No address, path or command output reaches a caller through it.
type Checked<T> = std::result::Result<T, &'static str>;

/// Its presence keeps the feature in Observe whatever the saved state says, until an
/// operator confirms blocking again and says so.
const EMERGENCY: &str = "emergency-stop";
const TRIAL: TimeDelta = TimeDelta::minutes(5);
/// The guard returns to Observe when the agent has not run for this long.
const AGENT_QUIET: TimeDelta = TimeDelta::seconds(90);
/// And when the dashboard has not asked for the status for this long.
const CONTACT_QUIET: TimeDelta = TimeDelta::minutes(5);
const ADDRESSES_FRESH: TimeDelta = TimeDelta::minutes(30);

/// Where the feature lives on Edge.
struct Site {
    /// The route file in the directory Traefik watches.
    block: PathBuf,
    /// Traefik's static configuration, which names the proxies it trusts.
    proxies: PathBuf,
    data: PathBuf,
    access_log: PathBuf,
    /// The CrowdSec command with its fixed arguments.
    cscli: Vec<String>,
    port: u16,
    /// The public names a block may cover.
    hosts: Vec<String>,
    /// Names that must keep answering from their own routes.
    admin: Vec<String>,
    #[cfg(not(target_os = "linux"))]
    lab: Lab,
}

#[cfg(target_os = "linux")]
mod edge {
    use super::{Checked, Site, state::Own};
    use crate::command;
    use chrono::Utc;
    use serde_json::Value;
    use std::{net::Ipv6Addr, time::Duration};

    /// Public apps whose requests Traefik logs. A name joins by a reviewed change to this
    /// list and never by being observed. Auth, the dashboard and every private name are
    /// administration or internal, and are not listed.
    const HOSTS: [&str; 7] = [
        "aiometadata.rajohan.no",
        "aiostreams.rajohan.no",
        "comet.rajohan.no",
        "cometnet.rajohan.no",
        "go.rajohan.no",
        "proxy.rajohan.no",
        "submaker.rajohan.no",
    ];
    const ADMIN: [&str; 2] = ["auth.rajohan.no", "dashboard.home.rajohan.no"];

    impl Site {
        pub(super) fn open() -> Checked<Self> {
            if !crate::local::root()
                || crate::short_hostname().ok().as_deref() != Some("edge")
            {
                return Err("security_edge_only");
            }
            Ok(Self {
                block: "/etc/homelab-edge/dynamic/homelab-security-block.yml".into(),
                proxies: "/etc/homelab-edge/traefik.yml".into(),
                data: "/var/lib/homelab-security".into(),
                access_log: "/var/log/traefik-edge/access.log".into(),
                cscli: [
                    "/usr/local/bin/cscli",
                    "--config",
                    "/etc/crowdsec/config.yaml",
                ]
                .map(str::to_owned)
                .to_vec(),
                port: 443,
                hosts: HOSTS.map(str::to_owned).to_vec(),
                admin: ADMIN.map(str::to_owned).to_vec(),
            })
        }

        pub(super) fn boot(&self) -> Checked<String> {
            std::fs::read_to_string("/proc/sys/kernel/random/boot_id")
                .map(|id| id.trim().to_owned())
                .map_err(|_| "security_boot_unknown")
        }

        /// The address the homelab reaches the internet from, and Edge's own global
        /// IPv6 addresses. The first is also the address of every device at home.
        pub(super) async fn own(&self) -> Checked<Own> {
            const FAILED: &str = "security_addresses_unknown";
            let ipv4 = crate::edge_ddns::public_ipv4()
                .await
                .ok()
                .and_then(|ip| ip.parse().ok())
                .ok_or(FAILED)?;
            let (status, text) = command::capture_with_timeout(
                "/usr/sbin/ip",
                ["-j", "-6", "address", "show", "scope", "global"],
                false,
                Duration::from_secs(5),
            )
            .await
            .map_err(|_| FAILED)?;
            if !status.success() {
                return Err(FAILED);
            }
            let interfaces: Vec<Value> =
                serde_json::from_str(&text).map_err(|_| FAILED)?;
            let ipv6 = interfaces
                .iter()
                .flat_map(|interface| {
                    interface["addr_info"].as_array().into_iter().flatten()
                })
                .filter_map(|address| address["local"].as_str()?.parse::<Ipv6Addr>().ok())
                .collect();
            Ok(Own {
                ipv4: Some(ipv4),
                ipv6,
                learned_at: Some(Utc::now()),
            })
        }

        pub(super) fn trust(
            &self,
            builder: reqwest_mcp::ClientBuilder,
        ) -> reqwest_mcp::ClientBuilder {
            builder
        }
    }
}

/// Only Edge has this feature. On a workstation the same code runs against a directory
/// tree, a Traefik and a CrowdSec the developer started on loopback, which is how every
/// path here is exercised with the real programs and made-up addresses.
#[cfg(not(target_os = "linux"))]
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Lab {
    block: PathBuf,
    proxies: PathBuf,
    data: PathBuf,
    access_log: PathBuf,
    cscli: Vec<String>,
    port: u16,
    hosts: Vec<String>,
    admin: Vec<String>,
    /// Holds the stand-in for the kernel's boot ID.
    boot: PathBuf,
    /// The certificate the workstation's Traefik serves.
    certificate: PathBuf,
    own_ipv4: Option<std::net::Ipv4Addr>,
    own_ipv6: Vec<std::net::Ipv6Addr>,
}

#[cfg(not(target_os = "linux"))]
impl Site {
    fn open() -> Checked<Self> {
        const MISSING: &str = "security_edge_only";
        let path = std::env::var_os("HOMELAB_EDGE_SECURITY_LAB").ok_or(MISSING)?;
        let lab: Lab = serde_json::from_slice(&fs::read(path).map_err(|_| MISSING)?)
            .map_err(|_| MISSING)?;
        Ok(Self {
            block: lab.block.clone(),
            proxies: lab.proxies.clone(),
            data: lab.data.clone(),
            access_log: lab.access_log.clone(),
            cscli: lab.cscli.clone(),
            port: lab.port,
            hosts: lab.hosts.clone(),
            admin: lab.admin.clone(),
            lab,
        })
    }

    fn boot(&self) -> Checked<String> {
        fs::read_to_string(&self.lab.boot)
            .map(|id| id.trim().to_owned())
            .map_err(|_| "security_boot_unknown")
    }

    async fn own(&self) -> Checked<state::Own> {
        Ok(state::Own {
            ipv4: Some(self.lab.own_ipv4.ok_or("security_addresses_unknown")?),
            ipv6: self.lab.own_ipv6.clone(),
            learned_at: Some(Utc::now()),
        })
    }

    /// A Windows program cannot open a socket without this variable, which the host
    /// tool clears like every other.
    fn workstation(&self, command: &mut tokio::process::Command) {
        if let Some(root) = std::env::var_os("SystemRoot") {
            command.env("SystemRoot", root);
        }
    }

    fn trust(&self, builder: reqwest_mcp::ClientBuilder) -> reqwest_mcp::ClientBuilder {
        match fs::read(&self.lab.certificate)
            .ok()
            .and_then(|pem| reqwest_mcp::Certificate::from_pem(&pem).ok())
        {
            Some(certificate) => builder.tls_certs_only([certificate]),
            None => builder,
        }
    }
}

#[derive(Deserialize)]
struct Traefik {
    #[serde(rename = "entryPoints")]
    entry_points: BTreeMap<String, EntryPoint>,
}

#[derive(Deserialize)]
struct EntryPoint {
    #[serde(rename = "forwardedHeaders")]
    forwarded: Option<Forwarded>,
}

#[derive(Deserialize)]
struct Forwarded {
    #[serde(default)]
    insecure: bool,
    #[serde(rename = "trustedIPs", default)]
    trusted: Vec<String>,
}

impl Site {
    /// One change at a time. A holder that hangs is killed by its unit's timeout, which
    /// frees the lock.
    fn lock(&self, patience: Duration) -> Checked<File> {
        const BUSY: &str = "security_busy";
        fs::create_dir_all(&self.data).map_err(|_| BUSY)?;
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.data.join("lock"))
            .map_err(|_| BUSY)?;
        let deadline = Instant::now() + patience;
        loop {
            match file.try_lock() {
                Ok(()) => return Ok(file),
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(_) => return Err(BUSY),
            }
        }
    }

    /// The proxies Traefik trusts to name the client, read from the configuration
    /// Traefik itself runs with, so this list cannot drift from the one that decides
    /// whose `X-Forwarded-For` is kept. A configuration that trusts every peer names
    /// nobody reliably, and then nobody is blocked.
    fn trusted(&self) -> Checked<Vec<Net>> {
        const UNKNOWN: &str = "security_addresses_unknown";
        let text = fs::read_to_string(&self.proxies).map_err(|_| UNKNOWN)?;
        let traefik: Traefik = serde_saphyr::from_str(&text).map_err(|_| UNKNOWN)?;
        let mut proxies = Vec::new();
        for forwarded in traefik
            .entry_points
            .values()
            .filter_map(|point| point.forwarded.as_ref())
        {
            if forwarded.insecure {
                return Err(UNKNOWN);
            }
            for net in &forwarded.trusted {
                proxies.push(Net::parse(net).ok_or(UNKNOWN)?);
            }
        }
        Ok(proxies)
    }

    /// Every address a block may not name, or nothing when one of the lists is unknown.
    fn shields(&self, own: &state::Own, now: DateTime<Utc>) -> Checked<Shields> {
        const UNKNOWN: &str = "security_addresses_unknown";
        if own.learned_at.is_none_or(|at| now - at > ADDRESSES_FRESH) {
            return Err(UNKNOWN);
        }
        let ipv4 = own.ipv4.ok_or(UNKNOWN)?;
        let mut nets = vec![Net::parse(&ipv4.to_string()).ok_or(UNKNOWN)?];
        // A home network is delegated at least a /56, and its devices use other subnets
        // of it than Edge does.
        nets.extend(own.ipv6.iter().map(|ip| Net::around(*ip, 56)));
        Ok(Shields {
            proxies: self.trusted()?,
            own: nets,
        })
    }
}

fn random() -> Checked<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| "security_random_unavailable")?;
    Ok(hex::encode(bytes))
}

/// The verbs the dashboard calls over its host connection.
pub(crate) async fn status() -> crate::Result<serde_json::Value> {
    let site = Site::open()?;
    let now = Utc::now();
    fs::create_dir_all(&site.data)?;
    site.beat("contact", now)?;
    Ok(report::build(&site, &site.load()?, now))
}

pub(crate) async fn control(
    request: control::Request,
) -> crate::Result<serde_json::Value> {
    let site = Site::open()?;
    Ok(control::run(&site, request).await?)
}

/// The verbs Edge runs itself: its timers, and an operator at the console.
pub(crate) async fn local(action: &str) -> crate::Result<()> {
    let site = Site::open()?;
    match action {
        "sync" => engine::sync(&site).await?,
        "guard" => engine::guard(&site).await?,
        "off" => engine::off(&site).await?,
        _ => return Err("Unknown host operation".into()),
    }
    Ok(())
}
