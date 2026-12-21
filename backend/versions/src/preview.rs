//! Exact identities approved together with a manually selected Homelab preview.
use crate::product::{STABLE, parse};
use serde::{Deserialize, Serialize};

/// Both archives belong to the same release. The host chooses its own architecture.
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Archives {
    pub version: String,
    pub amd64: String,
    pub arm64: String,
}

impl Archives {
    /// Keep the exact tag spelling, even when another spelling sorts identically.
    pub fn matches(&self, version: &str) -> bool {
        self.version == version
            && parse(version).is_some_and(|v| v.build != STABLE)
            && self.amd64 != self.arm64
            && [&self.amd64, &self.arm64].iter().all(|s| {
                s.len() == 64 && s.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            })
    }

    /// Return only a checked digest for the exact selected release.
    pub fn digest(&self, version: &str, architecture: &str) -> Option<&str> {
        if !self.matches(version) {
            return None;
        }
        match architecture {
            "amd64" => Some(&self.amd64),
            "arm64" => Some(&self.arm64),
            _ => None,
        }
    }

    /// An unknown installation or a downgrade needs separate operator review.
    pub fn newer_than(&self, installed: &str) -> bool {
        parse(installed)
            .zip(parse(&self.version))
            .is_some_and(|(old, new)| new > old)
    }
}
