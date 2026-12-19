//! Homelab product versions, shared with the standalone publisher and Windows builds.
//! Only the numeric Windows resource and precedence use this representation. Always
//! compare the original spelling for tag, file, manifest and image identity.

/// Stable builds sort after every preview of the same three-part release.
pub const STABLE: u16 = u16::MAX;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct Version {
    pub core: [u16; 3],
    pub build: u16,
}

impl Version {
    /// Numeric resource only. Display strings, release names and paths keep the full tag.
    pub fn windows(self) -> String {
        let [major, minor, patch] = self.core;
        format!("{major}.{minor}.{patch}.{}", self.build)
    }
}

fn number(s: &str) -> Option<u16> {
    if !(1..=4).contains(&s.len())
        || s.len() > 1 && s.starts_with('0')
        || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}

/// Release Please preserves the first tag's spelling. Prefer `-rc.1`, but it can
/// also start at `-rc` or increment `-rc1`. Never accept arbitrary path or tag text.
pub fn parse(s: &str) -> Option<Version> {
    let (core, build) = match s.split_once('-') {
        None => (s, STABLE),
        Some((core, suffix)) => {
            let (stage, tail) = suffix.split_at(
                suffix
                    .find(|c: char| !c.is_ascii_lowercase())
                    .unwrap_or(suffix.len()),
            );
            // Reserve a slot for the bare stage, then .0 through .9999.
            let start = match stage {
                "alpha" => 0,
                "beta" => 10_001,
                "preview" => 20_002,
                "rc" => 30_003,
                _ => return None,
            };
            let offset = if tail.is_empty() {
                0
            } else {
                number(tail.strip_prefix('.').unwrap_or(tail))? + 1
            };
            (core, start + offset)
        }
    };
    let mut parts = core.split('.');
    let core = [
        number(parts.next()?)?,
        number(parts.next()?)?,
        number(parts.next()?)?,
    ];
    parts.next().is_none().then_some(Version { core, build })
}
