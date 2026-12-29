//! Ask Traefik itself what it enforces. A request from Edge's own loopback address with
//! the probe value of a route file is refused only while Traefik has that file loaded,
//! so the answer comes from the place that refuses requests and not from any record.
//! Each of the two routes of a file answers its own probe header, so a list route that
//! Traefik did not load is told apart from one it did.
//!
//! Auth and the dashboard are asked the same way, and that is a check of its own: only
//! what each of them answers as itself counts. A public app that answers says nothing
//! about them, and they say nothing about what a route file refuses.
use super::{Site, rule};
use futures_util::future::join_all;
use reqwest_mcp::{Client, Response, Url, header::LOCATION, redirect::Policy};
use serde_json::Value;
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

/// One request to a name through Traefik on one of Edge's loopback addresses, with the
/// probe value in each of the given headers.
async fn get(
    site: &Site,
    host: &str,
    address: IpAddr,
    path: &str,
    (headers, nonce): (&[&str], &str),
) -> Option<Response> {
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
    let client = site.trust(builder).build().ok()?;
    let port = if site.port == 443 {
        String::new()
    } else {
        format!(":{}", site.port)
    };
    let mut request = client.get(format!("https://{host}{port}{path}"));
    for header in headers {
        request = request.header(*header, nonce);
    }
    request.send().await.ok()
}

/// Which of the two routes of a file refused, when one did.
fn refusal(response: &Response) -> Option<Answer> {
    let mark = response.headers().get(rule::MARK)?;
    match response.status().as_u16() {
        403 if mark == rule::BLOCKED => Some(Answer::Refused),
        403 if mark == rule::LISTED => Some(Answer::Listed),
        _ => None,
    }
}

async fn ask(
    site: &Site,
    host: &str,
    address: IpAddr,
    header: &str,
    nonce: &str,
) -> Answer {
    match get(site, host, address, "/", (&[header], nonce)).await {
        Some(response) => refusal(&response).unwrap_or(Answer::Passed),
        None => Answer::Silent,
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

/// What an administration name is asked, and the one answer that counts.
#[derive(Clone, Copy)]
enum Expected<'a> {
    /// Its health check answers 200 with this name of the service and `ok`, which is
    /// what Monitor's probes of the same address require.
    Health(&'a str),
    /// A page of the sign-in sends the browser to this name, and to this page of it
    /// when one is given.
    Leads(&'a str, Option<&'a str>),
}

/// What is wrong with one answer of an administration name, in a sentence for the
/// operator.
async fn wrong(
    site: &Site,
    (host, path, expected): (&str, &str, Expected<'_>),
    address: IpAddr,
    nonce: &str,
) -> Option<String> {
    let over = if address.is_ipv4() { "IPv4" } else { "IPv6" };
    let probes = [rule::PROBE, rule::LIST_PROBE];
    let Some(mut response) = get(site, host, address, path, (&probes, nonce)).await
    else {
        return Some(format!("{host} did not answer over {over}."));
    };
    if refusal(&response).is_some() {
        return Some(format!("The block route refused {host} over {over}."));
    }
    let status = response.status();
    match expected {
        Expected::Health(_) if status.as_u16() != 200 => Some(format!(
            "{host} answered its health check with HTTP {} over {over}.",
            status.as_u16()
        )),
        Expected::Health(service) => {
            let mut body = Vec::new();
            while body.len() <= 4096
                && let Ok(Some(part)) = response.chunk().await
            {
                body.extend_from_slice(&part);
            }
            let itself = serde_json::from_slice::<Value>(&body)
                .is_ok_and(|said| said["service"] == service && said["status"] == "ok");
            (!itself).then(|| {
                format!("{host} did not answer its health check as itself over {over}.")
            })
        }
        Expected::Leads(name, page) => {
            let leads = status.is_redirection()
                && response
                    .headers()
                    .get(LOCATION)
                    .and_then(|to| Url::parse(to.to_str().ok()?).ok())
                    .is_some_and(|to| {
                        to.scheme() == "https"
                            && to.host_str() == Some(name)
                            && page.is_none_or(|page| to.path() == page)
                    });
            (!leads).then(|| format!("{host}{path} did not lead to {name} over {over}."))
        }
    }
}

/// Whether Auth and the dashboard answer as themselves through Traefik, on both
/// address families and with the probe values of the route file: each answers its
/// health check, Auth's entry leads to the dashboard's sign-in, and that sign-in leads
/// to Auth. Nobody signs in. An error page, another service on the name and a refusal
/// by a route of the file all fail, and the first that does is what comes back.
pub(super) async fn administration(site: &Site, nonce: &str) -> Result<(), String> {
    let [auth, dashboard] = site.admin.as_slice() else {
        return Err("Auth and the dashboard are not named.".to_owned());
    };
    let asked = [
        (auth.as_str(), "/health/ready", Expected::Health("auth")),
        (
            dashboard.as_str(),
            "/health/ready",
            Expected::Health("dashboard"),
        ),
        (
            auth.as_str(),
            "/dashboard",
            Expected::Leads(dashboard, Some("/login")),
        ),
        (dashboard.as_str(), "/login", Expected::Leads(auth, None)),
    ];
    let answers = join_all(asked.into_iter().flat_map(|question| {
        LOOPBACK.map(|address| wrong(site, question, address, nonce))
    }));
    answers
        .await
        .into_iter()
        .flatten()
        .next()
        .map_or(Ok(()), Err)
}
