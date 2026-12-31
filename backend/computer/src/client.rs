use crate::Result;
use reqwest_mcp::{Client, Url, redirect::Policy};
use serde::de::DeserializeOwned;
use std::time::Duration;
use uuid::Uuid;

pub(crate) fn origin(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|_| "Invalid computer origin.")?;
    if !input
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("https://"))
        || input.len() > 512
        || input.contains(|c: char| c.is_whitespace() || c == '\\')
        || url.scheme() != "https"
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.path() != "/"
        || url.query().is_some()
        || url.fragment().is_some()
    {
        return Err("Enter the paired computer's HTTPS origin.");
    }
    Ok(url)
}

pub(crate) fn http() -> Result<Client> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    Client::builder()
        .https_only(true)
        .no_proxy()
        .redirect(Policy::none())
        .retry(reqwest_mcp::retry::never())
        .connect_timeout(Duration::from_secs(10))
        .build()
        .map_err(|_| "The computer HTTPS client is unavailable.")
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Failure {
    Unavailable,
    Rejected,
    InvalidReceipt,
}

pub(crate) async fn post<T: DeserializeOwned>(
    http: &Client,
    url: Url,
    credential: &str,
    body: &serde_json::Value,
    release_status: bool,
) -> std::result::Result<T, Failure> {
    post_bounded(
        http,
        url,
        credential,
        body,
        release_status,
        (4096, 4096),
        None,
    )
    .await
}

pub(crate) async fn post_bounded<T: DeserializeOwned>(
    http: &Client,
    url: Url,
    credential: &str,
    body: &serde_json::Value,
    release_status: bool,
    (max_request, max_response): (usize, usize),
    poll_id: Option<Uuid>,
) -> std::result::Result<T, Failure> {
    let bytes = serde_json::to_vec(body).map_err(|_| Failure::InvalidReceipt)?;
    if bytes.len() > max_request {
        return Err(Failure::InvalidReceipt);
    }
    let wait = matches!(
        url.path(),
        "/api/mira/computers/access/pending" | "/api/mira/computers/commands/claim"
    );
    let mut request = http
        .post(url)
        .bearer_auth(credential)
        .header("content-type", "application/json")
        .header("cache-control", "no-store")
        .body(bytes)
        .timeout(Duration::from_secs(10));
    if release_status {
        request = request.header("prefer", "homelab-release-status");
    } else if wait {
        request = request.header("prefer", "wait=2");
    }
    if let Some(id) = poll_id {
        request = request.header("idempotency-key", id.to_string());
    }
    let mut response = request.send().await.map_err(|_| Failure::Unavailable)?;
    let status = response.status();
    if !status.is_success() {
        return Err(if status.is_server_error() || status.as_u16() == 429 {
            Failure::Unavailable
        } else {
            Failure::Rejected
        });
    }
    if response
        .headers()
        .get("content-type")
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.split(';').next())
        .map(str::trim)
        != Some("application/json")
    {
        return Err(Failure::InvalidReceipt);
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| Failure::Unavailable)? {
        if chunk.len() > max_response - bytes.len() {
            return Err(Failure::InvalidReceipt);
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|_| Failure::InvalidReceipt)
}

pub(crate) async fn private_post<T: DeserializeOwned>(
    http: &Client,
    url: Url,
    credential: &str,
    include_prereleases: bool,
) -> Result<T> {
    let request = if include_prereleases {
        serde_json::json!({"includePrereleases":true})
    } else {
        serde_json::json!({})
    };
    post(http, url, credential, &request, true)
        .await
        .map_err(|e| match e {
            Failure::Unavailable => "The computer service is unavailable.",
            Failure::Rejected => "The computer service did not confirm the update.",
            Failure::InvalidReceipt => "Invalid update receipt.",
        })
}
