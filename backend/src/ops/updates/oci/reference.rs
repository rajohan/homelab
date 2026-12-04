use crate::ops::updates::regex;
use semver::Version;
pub(super) struct Source {
    pub hub: bool,
    pub repo: String,
    pub tag: String,
}
impl Source {
    pub fn parse(image: &str, tracking: Option<&str>) -> Option<Self> {
        let mut parts = image.split('@');
        let reference = parts.next()?;
        if parts.next().is_some_and(|s| !super::client::digest(s))
            || parts.next().is_some()
            || tracking.is_some_and(|s| {
                !regex!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(s)
            })
        {
            return None;
        }
        let (registry, name) = reference
            .split_once('/')
            .filter(|(first, _)| {
                first.contains(['.', ':'])
                    || *first == "localhost"
                    || first.bytes().any(|b| b.is_ascii_uppercase())
            })
            .unwrap_or(("docker.io", reference));
        let hub = matches!(
            registry,
            "docker.io" | "registry-1.docker.io" | "index.docker.io"
        );
        if !hub && registry != "ghcr.io" {
            return None;
        }
        let (repo, tag) = name.split_once(':').unwrap_or((name, "latest"));
        if !regex!(r"^[a-z0-9]+(?:[._-][a-z0-9]+)*(?:/[a-z0-9]+(?:[._-][a-z0-9]+)*)*$")
            .is_match(repo)
            || !regex!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(tag)
        {
            return None;
        }
        Some(Self {
            hub,
            repo: if hub && !repo.contains('/') {
                format!("library/{repo}")
            } else {
                repo.to_owned()
            },
            tag: tracking.unwrap_or(tag).to_owned(),
        })
    }
    pub fn origin(&self) -> &'static str {
        if self.hub {
            "https://registry-1.docker.io"
        } else {
            "https://ghcr.io"
        }
    }
    pub fn pin(&self, tag: &str, digest: Option<&str>) -> String {
        let prefix = if self.hub { "docker.io" } else { "ghcr.io" };
        let suffix = digest.map(|s| format!("@{s}")).unwrap_or_default();
        format!("{prefix}/{}:{tag}{suffix}", self.repo)
    }
}
pub(super) struct Tag {
    pub version: Version,
    pub prefix: String,
    pub flavor: String,
}
pub(super) fn tag(s: &str) -> Option<Tag> {
    let m=regex!(r"^(v?)([0-9]+\.[0-9]+\.[0-9]+)(-(?:alpine|bookworm|bullseye|trixie|slim)(?:[0-9.-]*))?$").captures(s)?;
    Some(Tag {
        version: m[2].parse().ok()?,
        prefix: m[1].into(),
        flavor: m.get(3).map_or("", |m| m.as_str()).into(),
    })
}
