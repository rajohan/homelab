use crate::Error;
use reqwest::{
    Client,
    header::{AUTHORIZATION, HeaderValue},
};
use serde::de::DeserializeOwned;
use std::{env, sync::OnceLock, time::Duration};
use url::Url;

pub(crate) fn failed() -> Error {
    Error(
        axum::http::StatusCode::BAD_GATEWAY,
        "The integration returned an invalid or incomplete response.".into(),
    )
}

pub(crate) fn client() -> Result<&'static Client, Error> {
    static CLIENT: OnceLock<Result<Client, ()>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            // reqwest has no built-in crypto provider here and panics unless one is installed.
            let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
            let mut builder = Client::builder()
                .user_agent("Homelab")
                .redirect(reqwest::redirect::Policy::none())
                .timeout(Duration::from_secs(15));
            if let Some(path) = env::var_os("NODE_EXTRA_CA_CERTS") {
                let bytes = std::fs::read(path).map_err(|_| ())?;
                for ca in reqwest::Certificate::from_pem_bundle(&bytes).map_err(|_| ())? {
                    builder = builder.add_root_certificate(ca);
                }
            }
            builder.build().map_err(|_| ())
        })
        .as_ref()
        .map_err(|_| failed())
}

pub(super) async fn github_request(
    url: &str,
    accept: &str,
) -> Result<reqwest::RequestBuilder, Error> {
    let url = Url::parse(url).map_err(|_| failed())?;
    if url.scheme() != "https"
        || url.host_str() != Some("api.github.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || !url.path().starts_with("/repos/")
    {
        return Err(failed());
    }
    let request = client()?.get(url).header("Accept", accept);
    Ok(match github_token().await? {
        Some(token) => request.bearer_auth(token),
        None => request,
    })
}
pub(in crate::ops) async fn github_token() -> Result<Option<String>, Error> {
    let Some(path) = env::var_os("HOMELAB_DASHBOARD_GITHUB_TOKEN_FILE") else {
        return Ok(None);
    };
    let raw = tokio::fs::read_to_string(path)
        .await
        .map_err(|_| failed())?;
    let token = raw.trim();
    if !(20..=255).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(failed());
    }
    Ok(Some(token.to_owned()))
}

pub(super) struct Endpoint {
    pub raw: String,
    base: Url,
    authorization: Option<HeaderValue>,
}

impl Endpoint {
    /// Both the base URL and its credential come from the same deployment configuration.
    pub fn optional(kind: &str) -> Result<Option<Self>, Error> {
        let name = format!("HOMELAB_DASHBOARD_{kind}");
        let Ok(raw) = env::var(format!("{name}_URL")) else {
            return Ok(None);
        };
        if raw.is_empty() {
            return Ok(None);
        }
        let base =
            Url::parse(&raw).map_err(|_| Error::bad("Invalid integration URL."))?;
        if !matches!(base.scheme(), "http" | "https")
            || base.host().is_none()
            || !base.username().is_empty()
            || base.password().is_some()
            || base.query().is_some()
            || base.fragment().is_some()
        {
            return Err(Error::bad(
                "Expected a credential-free HTTP(S) integration URL.",
            ));
        }
        let token = env::var(format!("{name}_TOKEN"))
            .ok()
            .filter(|s| !s.is_empty());
        let secret = if kind == "PBS" {
            let local_test =
                matches!(env::var("NODE_ENV").as_deref(), Ok("test" | "development"))
                    && base.host_str() == Some("127.0.0.1");
            if base.scheme() != "https" && !local_test {
                return Err(Error::bad("Backup catalog requires HTTPS."));
            }
            let token = token.ok_or_else(|| Error::bad("Missing PBS audit token."))?;
            if !regex::Regex::new(r"^[^\s@!:=]+@[^\s@!:=]+![^\s@!:=]+:[^\s:]+$")
                .expect("static PBS token pattern")
                .is_match(&token)
            {
                return Err(Error::bad("Invalid PBS audit token."));
            }
            Some(format!("PBSAPIToken={token}"))
        } else {
            token.map(|s| format!("Bearer {s}"))
        };
        let authorization = secret
            .map(|s| {
                let mut header = HeaderValue::from_str(&s)
                    .map_err(|_| Error::bad("Invalid integration credential."))?;
                header.set_sensitive(true);
                Ok::<_, Error>(header)
            })
            .transpose()?;
        Ok(Some(Self {
            raw,
            base,
            authorization,
        }))
    }
    pub fn url(&self, path: &str) -> Result<Url, Error> {
        Url::parse(&format!(
            "{}{path}",
            self.base.as_str().trim_end_matches('/')
        ))
        .map_err(|_| failed())
    }
    pub async fn read<T: DeserializeOwned>(&self, url: Url) -> Result<T, Error> {
        self.read_bounded(url, 2_000_000).await
    }
    pub async fn read_bounded<T: DeserializeOwned>(
        &self,
        url: Url,
        max_bytes: usize,
    ) -> Result<T, Error> {
        if url.origin() != self.base.origin() {
            return Err(failed());
        }
        let mut request = client()?.get(url);
        if let Some(auth) = &self.authorization {
            request = request.header(AUTHORIZATION, auth);
        }
        decode(request.send().await.map_err(|_| failed())?, max_bytes).await
    }
}

pub(crate) async fn decode<T: DeserializeOwned>(
    response: reqwest::Response,
    limit: usize,
) -> Result<T, Error> {
    serde_json::from_slice(&body(response, limit).await?).map_err(|_| failed())
}

pub(crate) async fn body(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, Error> {
    if !response.status().is_success()
        || response.content_length().is_some_and(|s| s > limit as u64)
    {
        return Err(failed());
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|_| failed())? {
        if bytes.len() + chunk.len() > limit {
            return Err(failed());
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

pub(super) fn hash_identity(value: &impl serde::Serialize) -> Result<String, Error> {
    Ok(super::sha256(&serde_json::to_vec(value)?))
}
