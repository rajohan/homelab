use super::Session;
use crate::{Result, digest::bytes_hash};
mod install;
pub(super) use install::apply as install;
use serde_json::{Value, json};
use std::time::Duration;
const VENDOR: &str = "/config/www/hjem/vendor";
const ASSET: &str = "bubble-card.js";
const LIMIT: u64 = 8 * 1024 * 1024;

fn version(s: &str) -> Option<[u32; 3]> {
    let mut result = [0; 3];
    let mut parts = s.split('.');
    for n in &mut result {
        let part = parts.next()?;
        if part.is_empty()
            || part.len() > 8
            || (part.len() > 1 && part.starts_with('0'))
            || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}
fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
async fn file_size(session: &Session, path: &str, limit: u64) -> Result<u64> {
    let stat = session.container(&["stat", "-c", "%f %s", path]).await?;
    let (mode, len) = stat
        .trim()
        .split_once(' ')
        .ok_or("Invalid resource metadata")?;
    let size: u64 = len.parse()?;
    if u32::from_str_radix(mode, 16)? & 0o170000 != 0o100000
        || !(1..=limit).contains(&size)
    {
        return Err("Invalid resource file".into());
    }
    Ok(size)
}
async fn document(session: &Session, path: &str, limit: u64) -> Result<(Value, String)> {
    let len = file_size(session, path, limit).await?;
    let text = session.container(&["cat", path]).await?;
    if text.len() as u64 != len {
        return Err("Resource changed while reading".into());
    }
    Ok((serde_json::from_str(&text)?, bytes_hash(text.as_bytes())))
}
const REGISTRY: &str = "/config/.storage/lovelace_resources";
async fn registration(session: &Session) -> Result<Option<String>> {
    let (resources, hash) = document(session, REGISTRY, 1_000_000).await?;
    let rows = resources["data"]["items"]
        .as_array()
        .ok_or("Invalid Lovelace registry")?;
    Ok((rows
        .iter()
        .filter(|r| {
            r["url"] == "/local/hjem/vendor/card-loader.js?card=bubble-card"
                && r["type"] == "module"
        })
        .count()
        == 1)
        .then_some(hash))
}
async fn installed(session: &Session) -> Result<(String, String)> {
    let manifest = document(session, &format!("{VENDOR}/manifest.json"), 65_536)
        .await?
        .0;
    let entries = manifest.as_array().ok_or("Invalid dashboard manifest")?;
    let mut matches = entries.iter().filter_map(|entry| {
        let name = entry["name"].as_str()?;
        let v = name.strip_prefix("bubble-card-")?.strip_suffix(".js")?;
        version(v).map(|_| (v, entry))
    });
    let (v, entry) = matches.next().ok_or("Dashboard resource missing")?;
    if matches.next().is_some() {
        return Err("Duplicate dashboard resource".into());
    }
    let path = format!("{VENDOR}/bubble-card-{v}.js");
    let size = file_size(session, &path, LIMIT).await?;
    let checksum = session.container(&["sha256sum", &path]).await?;
    let sha = checksum
        .split_whitespace()
        .next()
        .filter(|d| digest(d))
        .ok_or("Missing resource checksum")?;
    if entry["bytes"].as_u64() != Some(size) || entry["sha256"] != sha {
        return Err("Installed dashboard resource changed".into());
    }
    Ok((v.into(), sha.into()))
}
struct Release {
    version: String,
    digest: String,
    size: u64,
    url: String,
}
async fn release() -> Result<Release> {
    // rustls deprecates ring for lacking post-quantum key exchange; it stays until the provider is replaced.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = reqwest_mcp::Client::builder()
        .timeout(Duration::from_secs(8))
        .redirect(reqwest_mcp::redirect::Policy::none())
        .user_agent("Homelab-HA-updates")
        .build()?;
    let mut response = client
        .get("https://api.github.com/repos/Clooos/Bubble-Card/releases/latest")
        .send()
        .await?
        .error_for_status()?;
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if bytes.len() + chunk.len() > 1_000_000 {
            return Err("Release exceeded size limit".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    let latest: Value = serde_json::from_slice(&bytes)?;
    let ver = latest["tag_name"]
        .as_str()
        .and_then(|t| t.strip_prefix('v'))
        .filter(|v| version(v).is_some())
        .ok_or("Invalid dashboard release version")?;
    if latest["draft"] != false || latest["prerelease"] != false {
        return Err("Not a stable dashboard release".into());
    }
    let url =
        format!("https://github.com/Clooos/Bubble-Card/releases/download/v{ver}/{ASSET}");
    let assets = latest["assets"]
        .as_array()
        .ok_or("Missing release assets")?;
    let mut matches = assets
        .iter()
        .filter(|a| a["name"] == ASSET && a["browser_download_url"] == url);
    let asset = matches.next().ok_or("Dashboard release not found")?;
    let size = asset["size"]
        .as_u64()
        .filter(|n| (1..=LIMIT).contains(n))
        .ok_or("Invalid asset size")?;
    let checksum = asset["digest"]
        .as_str()
        .and_then(|s| s.strip_prefix("sha256:"))
        .filter(|s| digest(s))
        .ok_or("Missing asset checksum")?;
    if matches.next().is_some() {
        return Err("Ambiguous release asset".into());
    }
    Ok(Release {
        version: ver.into(),
        size,
        url,
        digest: checksum.into(),
    })
}
pub(super) async fn observe(session: &Session) -> Option<Value> {
    let mut item = json!({"id":"ha:card:bubble-card","name":"Bubble Card","kind":"application","installed":"Unknown","available":null,"status":"unknown","candidateVerified":false});
    match registration(session).await {
        Ok(None) => return None,
        Err(_) => return Some(item),
        Ok(Some(_)) => {}
    }
    if let Ok((current, checksum)) = installed(session).await {
        item["installed"] = current.clone().into();
        if let Ok(new) = release().await
            && version(&new.version) >= version(&current)
            && (current != new.version || new.digest == checksum)
        {
            item["status"] = if current == new.version {
                "current"
            } else {
                "available"
            }
            .into();
            item["available"] = new.version.into();
            item["candidateVerified"] = true.into();
            item["availableChecksum"] = new.digest.into();
        }
    }
    Some(item)
}
