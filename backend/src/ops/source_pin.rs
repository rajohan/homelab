//! Source versions and update feeds validated by both the build and the inventory collector.
use serde::{Deserialize, Serialize};

pub(crate) const HUB_INDEX: &str =
    include_str!("../../host/files/edge/etc/crowdsec/hub/.index.json");

/// Resolve the installed or upstream Hub pin. The source inventory expects at
/// least three numeric components, so Hub's major.minor gains a zero patch.
pub(crate) fn hub_release(index: &serde_json::Value) -> Option<(String, &str)> {
    let rule = &index["scenarios"]["crowdsecurity/http-generic-bf"];
    let version = rule["version"].as_str()?;
    let release = &rule["versions"][version];
    let digest = release["digest"].as_str()?;
    if rule["path"] != "scenarios/crowdsecurity/http-generic-bf.yaml"
        || release["deprecated"] != false
        || digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    let version = if version.split('.').count() == 2 {
        format!("{version}.0")
    } else {
        version.to_owned()
    };
    numeric(&version)?;
    Some((version, digest))
}

#[derive(Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase"
)]
pub(crate) enum Source {
    Github {
        repository: String,
        tag_prefix: String,
        #[serde(default = "dot")]
        separator: String,
    },
    Nuget {
        package: String,
    },
    Webview2Runtime,
    CrowdsecHub,
    Bun,
}
fn dot() -> String {
    ".".into()
}
#[derive(Deserialize)]
pub(crate) struct Pin {
    pub(crate) version: String,
    pub(crate) update: Source,
}
pub(crate) fn numeric(version: &str) -> Option<[u32; 4]> {
    let mut numbers = [0; 4];
    let mut count = 0;
    for part in version.split('.') {
        if part.is_empty() || part.len() > 9 || !part.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        *numbers.get_mut(count)? = part.parse().ok()?;
        count += 1;
    }
    (count >= 3).then_some(numbers)
}

impl Pin {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if numeric(&self.version).is_none() {
            return Err("Invalid release pin.");
        }
        let slug = |s: &str| {
            !s.is_empty()
                && s.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
                && s != "."
                && s != ".."
        };
        match &self.update {
            Source::Github {
                repository,
                tag_prefix,
                separator,
            } if repository.split('/').count() != 2
                || !repository.split('/').all(slug)
                || tag_prefix.len() > 40
                || !tag_prefix
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_-/".contains(&b))
                || !matches!(separator.as_str(), "." | "_") =>
            {
                return Err("Invalid source repository or tag pattern.");
            }
            Source::Nuget { package }
                if !slug(package)
                    || !package.bytes().all(|b| {
                        b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b)
                    }) =>
            {
                return Err("Invalid NuGet package.");
            }
            _ => (),
        }
        Ok(())
    }
}
