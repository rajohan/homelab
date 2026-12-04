use crate::{Result, client::private_post};
use reqwest_mcp::{Client, StatusCode, Url};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    fs::File,
    io::{AsyncSeekExt, AsyncWrite, AsyncWriteExt},
    time::{Instant, timeout_at},
};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Release {
    repository: String,
    version: String,
    revision: String,
    size: u64,
    sha256: String,
    valid_for_ms: u64,
}

fn version(s: &str) -> Result<[u16; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for part in &mut result {
        *part = parts
            .next()
            .filter(|s| {
                (1..=4).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
            })
            .and_then(|s| s.parse().ok())
            .ok_or("Invalid desktop version.")?;
    }
    if parts.next().is_some() {
        return Err("Invalid desktop version.");
    }
    Ok(result)
}

impl Release {
    fn asset(&self) -> Result<Url> {
        let valid_part = |s: &str| {
            (1..=100).contains(&s.len())
                && s.as_bytes()[0].is_ascii_alphanumeric()
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        };
        let hash = |s: &str, n| {
            s.len() == n
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        };
        if !self
            .repository
            .split_once('/')
            .is_some_and(|(owner, repo)| valid_part(owner) && valid_part(repo))
            || !hash(&self.revision, 40)
            || !hash(&self.sha256, 64)
            || !(1..=512 * 1024 * 1024).contains(&self.size)
            || !(1..=300_000).contains(&self.valid_for_ms)
        {
            return Err("Invalid Windows release receipt.");
        }
        version(&self.version)?;
        Url::parse(&format!("https://github.com/{}/releases/download/v{}/mira-computer-{}-windows-x64-setup.exe",
            self.repository, self.version, self.version)).map_err(|_| "Invalid release location.")
    }
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Pending {
    Publishing,
    Failed,
    Unverified,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Receipt {
    Candidate {
        #[serde(deserialize_with = "Option::deserialize")]
        update: Option<Release>,
    },
    Pending {
        update: (),
        status: Pending,
        version: String,
    },
}

enum Offer {
    Status(Value),
    Available {
        release: Release,
        asset: Url,
        expires: Instant,
    },
}

async fn discover(
    http: &Client,
    endpoint: &Url,
    token: &str,
    installed: [u16; 3],
) -> Result<Offer> {
    let start = Instant::now();
    let receipt: Receipt = private_post(http, endpoint.clone(), token).await?;
    let status = match receipt {
        Receipt::Candidate { update: None } => json!({"status":"unavailable"}),
        Receipt::Candidate {
            update: Some(release),
        } => {
            let asset = release.asset()?;
            let expires = start + Duration::from_millis(release.valid_for_ms);
            if Instant::now() >= expires {
                return Err("The update receipt expired.");
            }
            if version(&release.version)? > installed {
                return Ok(Offer::Available {
                    release,
                    asset,
                    expires,
                });
            }
            json!({"status":"current"})
        }
        Receipt::Pending {
            update: (),
            status,
            version: name,
        } => {
            if version(&name)? > installed {
                json!({"status":status,"version":name})
            } else {
                json!({"status":"current"})
            }
        }
    };
    Ok(Offer::Status(status))
}

fn asset_redirect(from: &Url, location: &str) -> Result<Url> {
    if location.len() > 8192 {
        return Err("Unexpected update redirect.");
    }
    let to = from
        .join(location)
        .map_err(|_| "Unexpected update redirect.")?;
    if to.scheme() != "https"
        || !to.username().is_empty()
        || to.password().is_some()
        || to.port().is_some()
        || !matches!(
            to.host_str(),
            Some(
                "release-assets.githubusercontent.com" | "objects.githubusercontent.com"
            )
        )
    {
        return Err("Unexpected update redirect.");
    }
    Ok(to)
}

async fn stage(http: &Client, mut asset: Url, release: &Release) -> Result<File> {
    let mut redirects = 0;
    let mut response = loop {
        // No private headers or cookies are copied to the asset request or its redirects.
        let response = http
            .get(asset.clone())
            .header("accept", "application/octet-stream")
            .send()
            .await
            .map_err(|_| "The installer download is unavailable.")?;
        if !response.status().is_redirection() {
            break response;
        }
        let location = response
            .headers()
            .get("location")
            .and_then(|h| h.to_str().ok())
            .filter(|_| redirects < 3)
            .ok_or("Unexpected update redirect.")?;
        asset = asset_redirect(&asset, location)?;
        redirects += 1;
    };
    if response.status() != StatusCode::OK
        || response.content_length().is_some_and(|n| n != release.size)
    {
        return Err("The installer does not match the release.");
    }
    let mut file = File::from_std(
        tempfile::tempfile().map_err(|_| "Could not stage the installer.")?,
    );
    let mut size = 0;
    let mut hash = Sha256::new();
    while let Some(bytes) = response
        .chunk()
        .await
        .map_err(|_| "The installer download was incomplete.")?
    {
        size += bytes.len() as u64;
        if size > release.size {
            return Err("The installer exceeds the verified size.");
        }
        hash.update(&bytes);
        file.write_all(&bytes)
            .await
            .map_err(|_| "Could not stage the installer.")?;
    }
    if size != release.size || hex::encode(hash.finalize()) != release.sha256 {
        return Err("The installer does not match the verified release.");
    }
    file.rewind()
        .await
        .map_err(|_| "Could not read the staged installer.")?;
    Ok(file)
}

async fn line(out: &mut (impl AsyncWrite + Unpin), data: &impl Serialize) -> Result<()> {
    let mut bytes = serde_json::to_vec(data).map_err(|_| "Invalid update receipt.")?;
    bytes.push(b'\n');
    out.write_all(&bytes)
        .await
        .map_err(|_| "The desktop session ended.")?;
    out.flush().await.map_err(|_| "The desktop session ended.")
}

pub(crate) async fn run(
    http: &Client,
    mut endpoint: Url,
    token: &str,
    installed: &str,
    download: bool,
    out: &mut (impl AsyncWrite + Unpin),
) -> Result<()> {
    endpoint.set_path("/api/mira/computers/update");
    let installed = version(installed)?;
    let (mut release, asset, expires) =
        match discover(http, &endpoint, token, installed).await? {
            Offer::Status(status) => return line(out, &status).await,
            Offer::Available {
                release,
                asset,
                expires,
            } => (release, asset, expires),
        };
    line(out, &json!({"version":release.version})).await?;
    if !download {
        return Ok(());
    }

    // Keep the verified file handle across the second private lookup and the handoff.
    let (mut file, confirmation, new_expiry) = timeout_at(expires, async {
        let file = stage(http, asset, &release).await?;
        match discover(http, &endpoint, token, installed).await? {
            Offer::Available {
                release: fresh,
                expires: next,
                ..
            } => Ok((file, fresh, next)),
            _ => Err("The update is no longer authorized."),
        }
    })
    .await
    .map_err(|_| "The update receipt expired.")??;
    release.valid_for_ms = confirmation.valid_for_ms;
    if release != confirmation {
        return Err("The verified release changed. Check again.");
    }
    release.valid_for_ms = new_expiry
        .saturating_duration_since(Instant::now())
        .as_millis() as u64;
    if release.valid_for_ms == 0 {
        return Err("The update receipt expired.");
    }
    line(out, &release).await?;
    let size = tokio::io::copy(&mut file, out)
        .await
        .map_err(|_| "The desktop session ended.")?;
    if size != release.size {
        return Err("The staged installer was incomplete.");
    }
    out.flush().await.map_err(|_| "The desktop session ended.")
}
