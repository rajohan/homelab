//! Manual and registered host diagnostics share the same read-only operations.
use super::*;
use crate::mira::turns;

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
                // Preserve the command fingerprint for plain paths in older saved approvals.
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
    fn entry(&self, c: &Config) -> Option<Entry> {
        let command = self.command()?;
        let binding =
            saved::binding(&c.owner.to_string(), c.target(&self.target).ok()?).ok()?;
        let command_hash = crate::ops::sha256(command.as_bytes());
        let revision = turns::fingerprint(&(1, self, &binding, &command_hash)).ok()?;
        Some(Entry {
            target: self.target.clone(),
            name: self.name.clone(),
            binding,
            command_hash,
            revision,
        })
    }
}
fn token(s: &str, limit: usize, extra: &[u8]) -> bool {
    s.len() <= limit
        && s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || extra.contains(&b))
}
#[derive(Serialize, Deserialize, PartialEq, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(in crate::mira) struct Entry {
    target: String,
    pub(in crate::mira) name: String,
    binding: String,
    command_hash: String,
    pub(in crate::mira) revision: String,
}
impl Entry {
    pub(super) fn matches(&self, target: &str, binding: &str, command: &str) -> bool {
        self.target == target
            && self.binding == binding
            && self.command_hash == crate::ops::sha256(command.as_bytes())
    }
    pub(super) fn current<'a>(&self, c: &'a Config) -> Option<&'a Registration> {
        let actual = c.registration(&self.target, &self.name)?;
        (actual.entry(c).as_ref() == Some(self)).then_some(actual)
    }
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
pub(in crate::mira) fn inventory() -> Option<Value> {
    let config = config_file().ok()?;
    let entries = config
        .inspections
        .iter()
        .map(|r| r.entry(&config))
        .collect::<Option<Vec<_>>>()?;
    (!entries.is_empty()).then(|| {
        json!({
            "key": "host-inspections",
            "owner": config.owner,
            "entries": entries,
        })
    })
}
pub(in crate::mira) async fn catalog<'a>(
    db: impl sqlx::PgExecutor<'a>,
    owner: &str,
) -> Result<Vec<Entry>, Error> {
    let rows = sqlx::query_scalar::<_, sqlx::types::Json<Vec<Entry>>>("SELECT e->'entries' FROM mira_runtime_status r CROSS JOIN LATERAL jsonb_array_elements(r.integrations) e
        WHERE r.id=1 AND r.ready AND r.heartbeat_at>clock_timestamp()-interval '45 seconds' AND e->>'key'='host-inspections' AND e->>'owner'=$1")
        .bind(owner)
        .fetch_optional(db)
        .await?;
    Ok(rows.map(|r| r.0).unwrap_or_default())
}
