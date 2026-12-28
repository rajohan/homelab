//! Ask Traefik itself what it enforces. A request from Edge's own loopback address with
//! the probe value of a route file is refused only while Traefik has that file loaded,
//! so the answer comes from the place that refuses requests and not from any record.
//! Each of the two routes of a file answers its own probe header, so a list route that
//! Traefik did not load is told apart from one it did.
use super::{Site, rule};
use futures_util::future::join_all;
use reqwest_mcp::{Client, redirect::Policy};
use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    time::Duration,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Answer {
    /// The block route answered.
    Refused,
    /// The list route answered.
    Listed,
    /// Traefik answered from another route.
    Passed,
    /// Nothing answered.
    Silent,
}

impl Answer {
    fn refuses(self) -> bool {
        matches!(self, Self::Refused | Self::Listed)
    }
}

const LOOPBACK: [IpAddr; 2] = [
    IpAddr::V4(Ipv4Addr::LOCALHOST),
    IpAddr::V6(Ipv6Addr::LOCALHOST),
];

async fn ask(
    site: &Site,
    host: &str,
    address: IpAddr,
    header: &str,
    nonce: &str,
) -> Answer {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    // The name resolves to loopback for this one request, so the certificate is still
    // checked against the name and the request never leaves Edge.
    let builder = Client::builder()
        .no_proxy()
        .https_only(true)
        .redirect(Policy::none())
        .resolve(host, SocketAddr::new(address, site.port))
        .connect_timeout(Duration::from_secs(2))
        .timeout(Duration::from_secs(4))
        .user_agent("homelab-edge-security");
    let Ok(client) = site.trust(builder).build() else {
        return Answer::Silent;
    };
    let port = if site.port == 443 {
        String::new()
    } else {
        format!(":{}", site.port)
    };
    match client
        .get(format!("https://{host}{port}/"))
        .header(header, nonce)
        .send()
        .await
    {
        Ok(response) if response.status().as_u16() == 403 => {
            match response.headers().get(rule::MARK) {
                Some(mark) if mark == rule::BLOCKED => Answer::Refused,
                Some(mark) if mark == rule::LISTED => Answer::Listed,
                _ => Answer::Passed,
            }
        }
        Ok(_) => Answer::Passed,
        Err(_) => Answer::Silent,
    }
}

/// Every name on both address families, asked together: a Traefik that hangs costs
/// one timeout and not one for each name.
async fn all(site: &Site, hosts: &[String], header: &str, nonce: &str) -> Vec<Answer> {
    join_all(
        hosts.iter().flat_map(|host| {
            LOOPBACK.map(|address| ask(site, host, address, header, nonce))
        }),
    )
    .await
}

/// The answers to both probes.
async fn both(site: &Site, hosts: &[String], nonce: &str) -> Vec<Answer> {
    let mut answers = all(site, hosts, rule::PROBE, nonce).await;
    answers.extend(all(site, hosts, rule::LIST_PROBE, nonce).await);
    answers
}

/// Whether Traefik refuses with this route file on every selected name and on both
/// address families: with its block route, and with its list route when the file has
/// one. Traefik reloads a changed file within a few seconds; a file with a long list
/// takes the longest.
pub(super) async fn enforcing(
    site: &Site,
    hosts: &[String],
    nonce: &str,
    listed: bool,
) -> bool {
    for attempt in 0..12 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
        let blocked = all(site, hosts, rule::PROBE, nonce).await;
        if blocked.is_empty() || blocked.iter().any(|answer| *answer != Answer::Refused) {
            continue;
        }
        if !listed
            || all(site, hosts, rule::LIST_PROBE, nonce)
                .await
                .iter()
                .all(|answer| *answer == Answer::Listed)
        {
            return true;
        }
    }
    false
}

pub(super) struct Lifted {
    /// No name on either address family is refused with the probe value.
    pub open: bool,
    /// Traefik answered at least once, so `open` is its answer and not its silence.
    pub answered: bool,
}

/// Whether Traefik has stopped refusing with this route file. `hosts` are names the
/// file covers: an answer from another route on one of them shows the file is not
/// loaded, which an answer on any other name would not.
pub(super) async fn lifted(site: &Site, hosts: &[String], nonce: &str) -> Lifted {
    let mut lifted = Lifted {
        open: false,
        answered: false,
    };
    for attempt in 0..8 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
        let answers = both(site, hosts, nonce).await;
        lifted.answered = answers.iter().any(|answer| *answer != Answer::Silent);
        lifted.open = !answers.iter().any(|answer| answer.refuses());
        if lifted.open {
            break;
        }
    }
    lifted
}

/// Whether every administration name answers from its own route: neither route of the
/// file ever names them, and this measures it after every change. A name that stays
/// silent on both address families is not verified, whatever the other names answer.
pub(super) async fn administration(site: &Site, nonce: &str) -> bool {
    let answers = both(site, &site.admin, nonce).await;
    let names = site.admin.len() * LOOPBACK.len();
    // The answers of one name on both address families at a time, to each probe.
    !answers.is_empty()
        && !answers.iter().any(|answer| answer.refuses())
        && answers[..names.min(answers.len())]
            .chunks(LOOPBACK.len())
            .all(|name| name.contains(&Answer::Passed))
}
