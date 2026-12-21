use crate::{Result, software::hex};
use reqwest_mcp::{Client, Url, header::LOCATION, redirect::Policy};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{io::Write, sync::OnceLock, time::Duration};

pub(super) struct Fetch<'a> {
    client: OnceLock<reqwest_mcp::Result<Client>>,
    token: Option<&'a str>,
}
impl<'a> Fetch<'a> {
    pub fn new(token: Option<&'a str>) -> Result<Self> {
        if token.is_some_and(|s| {
            !(20..=255).contains(&s.len())
                || !s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
        }) {
            return Err("invalid_release_credential".into());
        }
        Ok(Self {
            client: OnceLock::new(),
            token,
        })
    }

    /// Local checks and offline operations do not depend on the host TLS setup.
    fn client(&self) -> Result<&Client> {
        self.client
            .get_or_init(|| {
                let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
                Client::builder()
                    .no_proxy()
                    .https_only(true)
                    .redirect(Policy::none())
                    .connect_timeout(Duration::from_secs(15))
                    .read_timeout(Duration::from_secs(30))
                    .timeout(Duration::from_secs(240))
                    .user_agent("Homelab-Updater")
                    .build()
            })
            .as_ref()
            .map_err(|_| "release_client_unavailable".into())
    }
    pub async fn copy(
        &self,
        uri: &str,
        limit: usize,
        mut sink: impl Write,
    ) -> Result<String> {
        let mut url = Url::parse(uri)?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(240);
        for _ in 0..8 {
            if url.scheme() != "https"
                || url.port().is_some()
                || !url.username().is_empty()
                || url.password().is_some()
                || !matches!(
                    url.host_str(),
                    Some(
                        "github.com"
                            | "release-assets.githubusercontent.com"
                            | "objects.githubusercontent.com"
                            | "updates.nextcloud.com"
                            | "api.github.com"
                            | "pypi.org"
                            | "files.pythonhosted.org"
                            | "nodejs.org"
                    )
                )
            {
                return Err("unexpected_release_origin".into());
            }
            let auth = url.host_str() == Some("api.github.com")
                && url.path().starts_with("/repos/")
                && self.token.is_some();
            let mut get = self.client()?.get(url.clone());
            if auth {
                get = get.bearer_auth(self.token.unwrap_or_default());
            }
            let mut response = tokio::time::timeout_at(deadline, get.send())
                .await
                .map_err(|_| "release_download_timeout")?
                .map_err(|_| "release_download_failed")?;
            if response.status().is_redirection() {
                if auth {
                    return Err("unexpected_release_redirect".into());
                }
                url = url.join(
                    response
                        .headers()
                        .get(LOCATION)
                        .and_then(|v| v.to_str().ok())
                        .ok_or("invalid_release_redirect")?,
                )?;
                continue;
            }
            if matches!(response.status().as_u16(), 403 | 429)
                && (response
                    .headers()
                    .get("x-ratelimit-remaining")
                    .is_some_and(|v| v == "0")
                    || response.headers().contains_key("retry-after"))
            {
                return Err("release_rate_limited".into());
            }
            let expected = response.content_length();
            if response.status().as_u16() != 200
                || expected.is_some_and(|s| s > limit as u64)
            {
                return Err("release_download_failed".into());
            }
            let mut total = 0usize;
            let mut hash = Sha256::new();
            while let Some(data) = tokio::time::timeout_at(deadline, response.chunk())
                .await
                .map_err(|_| "release_download_timeout")?
                .map_err(|_| "release_download_failed")?
            {
                total = total
                    .checked_add(data.len())
                    .filter(|s| *s <= limit)
                    .ok_or("release_artifact_too_large")?;
                hash.update(&data);
                sink.write_all(&data)?;
            }
            if expected.is_some_and(|s| s != total as u64) {
                return Err("incomplete_release_artifact".into());
            }
            return Ok(hex::encode(hash.finalize()));
        }
        Err("unexpected_release_redirect".into())
    }
    pub async fn bytes(&self, url: &str, limit: usize) -> Result<Vec<u8>> {
        let mut b = Vec::new();
        self.copy(url, limit, &mut b).await?;
        Ok(b)
    }
    pub async fn json(&self, url: &str) -> Result<Value> {
        Ok(serde_json::from_slice(&self.bytes(url, 2_000_000).await?)?)
    }
    pub async fn sums(&self, url: &str, filename: &str) -> Result<String> {
        let text = String::from_utf8(self.bytes(url, 1_048_576).await?)?;
        let mut found = text.lines().filter_map(|line| {
            let mut parts = line.split_whitespace();
            let hash = parts.next()?;
            let name = parts
                .next()?
                .trim_start_matches('*')
                .trim_start_matches("./")
                .trim_start_matches('*');
            (name == filename && parts.next().is_none()).then_some(hash)
        });
        let digest = found
            .next()
            .filter(|s| hex(s, 64))
            .ok_or("missing_release_checksum")?;
        if found.next().is_some() {
            return Err("ambiguous_release_checksum".into());
        }
        Ok(digest.to_owned())
    }
    pub async fn github(
        &self,
        repo: &str,
        tag: &str,
        name: &str,
        checksum: Option<&str>,
    ) -> Result<(String, String)> {
        self.github_asset(repo, tag, name, checksum, false).await
    }
    /// The archive supplying this installed binary can be a manually staged preview.
    pub async fn own_archive(&self, name: &str) -> Result<(String, String)> {
        let version = env!("CARGO_PKG_VERSION");
        let parsed = homelab_versions::product::parse(version)
            .ok_or("release_metadata_changed")?;
        self.github_asset(
            "rajohan/homelab",
            &format!("v{version}"),
            name,
            None,
            parsed.build != homelab_versions::product::STABLE,
        )
        .await
    }
    pub(super) async fn github_asset(
        &self,
        repo: &str,
        tag: &str,
        name: &str,
        checksum: Option<&str>,
        prerelease: bool,
    ) -> Result<(String, String)> {
        let base = format!("https://github.com/{repo}/releases/download/{tag}/");
        let url = format!("{base}{name}");
        let meta = self
            .json(&format!(
                "https://api.github.com/repos/{repo}/releases/tags/{tag}"
            ))
            .await?;
        if meta["tag_name"] != tag
            || meta["draft"] != false
            || meta["prerelease"] != prerelease
        {
            return Err("release_metadata_changed".into());
        }
        let mut assets = meta["assets"]
            .as_array()
            .ok_or("invalid_release_metadata")?
            .iter()
            .filter(|a| a["name"] == name);
        let asset = assets.next().ok_or("missing_release_artifact")?;
        if assets.next().is_some()
            || asset["browser_download_url"] != url
            || prerelease && asset["state"] != "uploaded"
        {
            return Err("ambiguous_release_artifact".into());
        }
        let hash = if let Some(s) = asset["digest"]
            .as_str()
            .and_then(|s| s.strip_prefix("sha256:"))
            .filter(|s| hex(s, 64))
        {
            s.into()
        } else {
            self.sums(
                &format!("{base}{}", checksum.ok_or("missing_release_checksum")?),
                name,
            )
            .await?
        };
        Ok((url, hash))
    }
}
