//! Source versions and update feeds validated by both the build and the inventory collector.
use serde::{Deserialize, Serialize};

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
    Bun,
    BunCanary,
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

impl Source {
    /// Stable feeds use up to four numeric components. Bun's Canary feed adds a date and build number.
    pub(crate) fn version_key(&self, version: &str) -> Option<([u32; 4], u32, u32)> {
        if !matches!(self, Self::BunCanary) {
            return numeric(version).map(|release| (release, 0, 0));
        }
        let (base, suffix) = version.split_once("-canary.")?;
        let (date, build) = suffix.split_once('.')?;
        if base.split('.').count() != 3
            || date.len() != 8
            || build.is_empty()
            || build.len() > 9
            || !date
                .bytes()
                .chain(build.bytes())
                .all(|c| c.is_ascii_digit())
        {
            return None;
        }
        Some((numeric(base)?, date.parse().ok()?, build.parse().ok()?))
    }
}

impl Pin {
    pub(crate) fn validate(&self) -> Result<(), &'static str> {
        if self.update.version_key(&self.version).is_none() {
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
