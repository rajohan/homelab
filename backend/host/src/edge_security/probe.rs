//! Ask Traefik itself what it enforces. A request from Edge's own loopback address with
//! the probe value of a route file is refused only while Traefik has that file loaded,
//! so the answer comes from the place that refuses requests and not from any record.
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
    /// Traefik answered from another route.
    Passed,
    /// Nothing answered.
    Silent,
}

const LOOPBACK: [IpAddr; 2] = [
    IpAddr::V4(Ipv4Addr::LOCALHOST),
    IpAddr::V6(Ipv6Addr::LOCALHOST),
];

async fn ask(site: &Site, host: &str, address: IpAddr, nonce: &str) -> Answer {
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
        .header(rule::PROBE, nonce)
        .send()
        .await
    {
        Ok(response)
            if response.status().as_u16() == 403
                && response
                    .headers()
                    .get(rule::MARK)
                    .is_some_and(|mark| mark == rule::BLOCKED) =>
        {
            Answer::Refused
        }
        Ok(_) => Answer::Passed,
        Err(_) => Answer::Silent,
    }
}

/// Every name on both address families, asked together: a Traefik that hangs costs
/// one timeout and not one for each name.
async fn all(site: &Site, hosts: &[String], nonce: &str) -> Vec<Answer> {
    join_all(
        hosts
            .iter()
            .flat_map(|host| LOOPBACK.map(|address| ask(site, host, address, nonce))),
    )
    .await
}

/// Whether Traefik refuses with this route file on every selected name and on both
/// address families. Traefik reloads a changed file within two seconds.
pub(super) async fn enforcing(site: &Site, hosts: &[String], nonce: &str) -> bool {
    for attempt in 0..8 {
        if attempt > 0 {
            tokio::time::sleep(Duration::from_millis(750)).await;
        }
        let answers = all(site, hosts, nonce).await;
        if !answers.is_empty() && answers.iter().all(|answer| *answer == Answer::Refused)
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
        let answers = all(site, hosts, nonce).await;
        lifted.answered = answers.iter().any(|answer| *answer != Answer::Silent);
        lifted.open = answers.iter().all(|answer| *answer != Answer::Refused);
        if lifted.open {
            break;
        }
    }
    lifted
}

/// Whether every administration name answers from its own route: the block route never
/// names them, and this measures it after every change. A name that stays silent on
/// both address families is not verified, whatever the other names answer.
pub(super) async fn administration(site: &Site, nonce: &str) -> bool {
    let answers = all(site, &site.admin, nonce).await;
    // The answers of one name on both address families at a time.
    !answers.is_empty()
        && answers.chunks(LOOPBACK.len()).all(|name| {
            !name.contains(&Answer::Refused) && name.contains(&Answer::Passed)
        })
}
