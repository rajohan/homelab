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

/// Both ends of the pipe enforce the channel selected on this PC.
pub(crate) fn version(
    s: &str,
    include_prereleases: bool,
) -> Result<crate::product::Version, &'static str> {
    crate::product::parse(s)
        .filter(|v| include_prereleases || v.build == crate::product::STABLE)
        .ok_or("Invalid desktop version for the selected channel.")
}

impl Release {
    pub(crate) fn asset_url(
        &self,
        include_prereleases: bool,
    ) -> Result<String, &'static str> {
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
        version(&self.version, include_prereleases)?;
        Ok(format!(
            "https://github.com/{}/releases/download/v{}/mira-computer-{}-windows-x64-setup.exe",
            self.repository, self.version, self.version
        ))
    }
}
