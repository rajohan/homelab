use super::reference::Source;
use crate::{
    Error,
    ops::{
        http::{client, decode, failed},
        updates::regex,
    },
};
use reqwest::{StatusCode, header};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{HashMap, VecDeque},
    env,
    sync::{Arc, Mutex, OnceLock},
    time::{Duration, Instant},
};
use url::Url;

const ACCEPT: &str = "application/vnd.oci.image.index.v1+json, application/vnd.docker.distribution.manifest.list.v2+json, application/vnd.oci.image.manifest.v1+json, application/vnd.docker.distribution.manifest.v2+json";
#[derive(Clone)]
pub(super) struct Response {
    pub body: Arc<Value>,
    pub digest: Option<String>,
    pub more: bool,
}
#[derive(Default)]
struct Cache {
    entries: VecDeque<(String, Instant, usize, Response)>,
    blocked: HashMap<&'static str, Instant>,
    size: usize,
}
static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
fn cache() -> &'static Mutex<Cache> {
    CACHE.get_or_init(Default::default)
}
pub(super) fn digest(value: &str) -> bool {
    regex!(r"^sha256:[a-f0-9]{64}$").is_match(value)
}

pub(super) struct Reader<'a> {
    pub source: &'a Source,
    token: Option<String>,
}
impl<'a> Reader<'a> {
    pub fn new(source: &'a Source) -> Self {
        Self {
            source,
            token: None,
        }
    }
    async fn token(&self, challenge: &str) -> Result<String, Error> {
        let (origin, service) = if self.source.hub {
            ("https://auth.docker.io/token", "registry.docker.io")
        } else {
            ("https://ghcr.io/token", "ghcr.io")
        };
        if !regex!(r"(?i)^Bearer ").is_match(challenge)
            || regex!(r#"realm="([^"]+)""#)
                .captures(challenge)
                .as_ref()
                .map(|m| &m[1])
                != Some(origin)
        {
            return Err(failed());
        }
        let mut url = Url::parse(origin).map_err(|_| failed())?;
        url.query_pairs_mut()
            .append_pair("service", service)
            .append_pair("scope", &format!("repository:{}:pull", self.source.repo));
        let mut request = client()?.get(url);
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Credential {
            username: String,
            token: String,
        }
        if self.source.hub
            && let Some(file) =
                env::var_os("HOMELAB_DASHBOARD_DOCKER_HUB_CREDENTIAL_FILE")
        {
            let d: Credential = serde_json::from_slice(
                &tokio::fs::read(file).await.map_err(|_| failed())?,
            )
            .map_err(|_| failed())?;
            if !regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]{1,99}$").is_match(&d.username)
                || !(10..=1024).contains(&d.token.len())
                || !d.token.bytes().all(|b| b.is_ascii_graphic())
            {
                return Err(failed());
            }
            request = request.basic_auth(d.username, Some(d.token));
        }
        let result = request.send().await.map_err(|_| failed())?;
        let body: Value = decode(self.limit(result)?, 2_000_000).await?;
        body["token"]
            .as_str()
            .or(body["access_token"].as_str())
            .filter(|s| !s.is_empty() && s.len() <= 16_384)
            .map(str::to_owned)
            .ok_or_else(failed)
    }
    fn limit(&self, response: reqwest::Response) -> Result<reqwest::Response, Error> {
        if response.status() != StatusCode::TOO_MANY_REQUESTS {
            return Ok(response);
        }
        let retry = response
            .headers()
            .get(header::RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| {
                v.parse::<u64>().ok().or_else(|| {
                    chrono::DateTime::parse_from_rfc2822(v).ok().map(|dt| {
                        (dt.timestamp() - chrono::Utc::now().timestamp()).max(0) as u64
                    })
                })
            })
            .unwrap_or(60);
        cache().lock().map_err(|_| failed())?.blocked.insert(
            self.source.origin(),
            Instant::now() + Duration::from_secs(retry.clamp(60, 21600)),
        );
        Err(failed())
    }
    pub async fn read(&mut self, kind: &str, selector: &str) -> Result<Response, Error> {
        let blob = kind == "blobs";
        let mut url = if kind == "hub" {
            let (namespace, repo) = self
                .source
                .repo
                .split_once('/')
                .filter(|(_, r)| !r.contains('/'))
                .ok_or_else(failed)?;
            if !self.source.hub {
                return Err(failed());
            }
            let mut url=Url::parse(&format!("https://hub.docker.com/v2/namespaces/{namespace}/repositories/{repo}/tags")).map_err(|_|failed())?;
            url.query_pairs_mut()
                .append_pair("page", selector)
                .append_pair("page_size", "100")
                .append_pair("ordering", "last_updated");
            url
        } else if kind == "tags" {
            let mut url = Url::parse(&format!(
                "{}/v2/{}/tags/list",
                self.source.origin(),
                self.source.repo
            ))
            .map_err(|_| failed())?;
            url.query_pairs_mut()
                .append_pair("n", &super::GHCR_PAGE_SIZE.to_string());
            if !selector.is_empty() {
                url.query_pairs_mut().append_pair("last", selector);
            }
            url
        } else {
            if (!blob && kind != "manifests")
                || (!digest(selector)
                    && !regex!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(selector))
            {
                return Err(failed());
            }
            Url::parse(&format!(
                "{}/v2/{}/{kind}/{selector}",
                self.source.origin(),
                self.source.repo
            ))
            .map_err(|_| failed())?
        };
        let key = url.as_str().to_owned();
        let now = Instant::now();
        {
            let state = cache().lock().map_err(|_| failed())?;
            if let Some((_, _, _, r)) = state
                .entries
                .iter()
                .find(|(k, end, _, _)| k == &key && *end > now)
            {
                return Ok(r.clone());
            }
            if state
                .blocked
                .get(self.source.origin())
                .is_some_and(|&t| t > now)
            {
                return Err(failed());
            }
        }
        let send = |url: Url, t: Option<&str>| {
            let request = client()?.get(url).header(header::ACCEPT, ACCEPT);
            Ok::<_, Error>(if let Some(t) = t {
                request.bearer_auth(t)
            } else {
                request
            })
        };
        let mut response = send(
            url.clone(),
            if kind == "hub" {
                None
            } else {
                self.token.as_deref()
            },
        )?
        .send()
        .await
        .map_err(|_| failed())?;
        if kind != "hub"
            && response.status() == StatusCode::UNAUTHORIZED
            && self.token.is_none()
        {
            let challenge = response
                .headers()
                .get(header::WWW_AUTHENTICATE)
                .and_then(|h| h.to_str().ok())
                .ok_or_else(failed)?
                .to_owned();
            drop(response);
            self.token = Some(self.token(&challenge).await?);
            response = send(url.clone(), self.token.as_deref())?
                .send()
                .await
                .map_err(|_| failed())?;
        }
        for hop in 0..=4 {
            if !blob || !matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308)
            {
                break;
            }
            let location = response
                .headers()
                .get(header::LOCATION)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(failed)?;
            url = url.join(location).map_err(|_| failed())?;
            if hop == 4
                || url.scheme() != "https"
                || !url.username().is_empty()
                || url.password().is_some()
                || url.fragment().is_some()
                || url.port().is_some()
                || !match url.host_str() {
                    Some(
                        "production.cloudfront.docker.com"
                        | "production.cloudflare.docker.com"
                        | "docker-images-prod.6aa30f8b08e16409b46e0173d6de2f56.r2.cloudflarestorage.com",
                    ) => self.source.hub,
                    Some("pkg-containers.githubusercontent.com") => !self.source.hub,
                    _ => false,
                }
            {
                return Err(failed());
            }
            drop(response);
            response = client()?
                .get(url.clone())
                .header(header::ACCEPT, "application/json")
                .send()
                .await
                .map_err(|_| failed())?;
        }
        let response = self.limit(response)?;
        let checksum = response
            .headers()
            .get("docker-content-digest")
            .and_then(|v| v.to_str().ok())
            .filter(|s| digest(s))
            .map(str::to_owned);
        let more = response.headers().contains_key(header::LINK);
        let bytes = crate::ops::http::body(response, 2_000_000).await?;
        let size = bytes.len();
        let body: Value = serde_json::from_slice(&bytes).map_err(|_| failed())?;
        let r = Response {
            body: Arc::new(body),
            digest: checksum,
            more,
        };
        let mut state = cache().lock().map_err(|_| failed())?;
        while state.size + size > 8_000_000 || state.entries.len() >= 128 {
            if let Some((_, _, n, _)) = state.entries.pop_front() {
                state.size -= n;
            } else {
                break;
            }
        }
        state
            .entries
            .push_back((key, now + Duration::from_secs(600), size, r.clone()));
        state.size += size;
        Ok(r)
    }
}
