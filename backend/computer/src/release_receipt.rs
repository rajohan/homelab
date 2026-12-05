//! Receipt checked on both sides of the Windows update pipe.
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub(crate) struct Release {
    pub(crate) repository: String,
    pub(crate) version: String,
    pub(crate) revision: String,
    pub(crate) size: u64,
    pub(crate) sha256: String,
    pub(crate) valid_for_ms: u64,
}

pub(crate) fn version(s: &str) -> Result<[u16; 3], &'static str> {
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
    pub(crate) fn asset_url(&self) -> Result<String, &'static str> {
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
        Ok(format!(
            "https://github.com/{}/releases/download/v{}/mira-computer-{}-windows-x64-setup.exe",
            self.repository, self.version, self.version
        ))
    }
}
