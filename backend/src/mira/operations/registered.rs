//! Manual and registered host diagnostics share the same read-only operations.
use super::*;

#[derive(Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub(super) struct Registration {
    pub target: String,
    pub name: String,
    recipe: Recipe,
}

#[derive(Serialize, Deserialize, JsonSchema, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Recipe {
    ServiceState { unit: String },
    ServiceJournal { unit: String },
    FilesystemUsage { path: String },
    DirectoryUsage { path: String },
    PackageVersion { package: String },
}

impl Recipe {
    pub(super) fn command(&self) -> Option<String> {
        match self {
            Recipe::ServiceState { unit } | Recipe::ServiceJournal { unit }
                if unit.ends_with(".service") && token(unit, 255, b".@_-") =>
            {
                if matches!(self, Self::ServiceJournal { .. }) {
                    Some(format!("journalctl --no-pager -n 50 -u {unit}"))
                } else {
                    Some(format!("systemctl is-active {unit}"))
                }
            }
            Recipe::FilesystemUsage { path } | Recipe::DirectoryUsage { path }
                if path.starts_with('/')
                    && path.len() <= 4096
                    && !path.chars().any(char::is_control) =>
            {
                let path = if path
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"/._-".contains(&b))
                {
                    path.to_owned()
                } else {
                    format!("'{}'", path.replace('\'', "'\\''"))
                };
                if matches!(self, Self::DirectoryUsage { .. }) {
                    Some(format!("du -xh -d 1 -- {path}"))
                } else {
                    Some(format!("df -h {path}"))
                }
            }
            Recipe::PackageVersion { package }
                if token(package, 160, b".+-:")
                    && !package.bytes().any(|c| c.is_ascii_uppercase()) =>
            {
                Some(format!("dpkg-query --show {package}"))
            }
            _ => None,
        }
    }
}

impl Registration {
    pub fn command(&self) -> Option<String> {
        self.recipe.command()
    }
}
pub(super) fn token(s: &str, limit: usize, extra: &[u8]) -> bool {
    s.len() <= limit
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}
impl Config {
    pub(super) fn registration(
        &self,
        target: &str,
        selected: &str,
    ) -> Option<&Registration> {
        self.inspections
            .iter()
            .find(|r| r.target == target && r.name == selected)
    }
    pub(super) fn valid_registrations(&self) -> bool {
        let mut names = HashSet::new();
        let mut commands = HashSet::new();
        self.inspections.len() <= 128
            && self.inspections.iter().all(|i| {
                name(&i.name, false)
                    && names.insert((&i.target, &i.name))
                    && self.target(&i.target).is_ok()
                    && i.command().is_some_and(|c| commands.insert((&i.target, c)))
            })
    }
}
