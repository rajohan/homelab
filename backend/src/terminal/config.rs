//! The reviewed, operator-owned terminal target catalog.
use serde::Deserialize;
use std::{collections::HashSet, path::Path};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Config {
    /// Dashboard operators allowed to open shells.
    pub owners: Vec<Uuid>,
    pub targets: Vec<Target>,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Target {
    pub id: String,
    pub label: String,
    pub host: String,
    pub user: String,
    #[serde(default = "default_port")]
    pub port: u16,
    pub identity_file: String,
    pub known_hosts_file: String,
}

fn default_port() -> u16 {
    22
}

fn path(s: &str) -> bool {
    s.starts_with('/') && s.len() <= 4096 && !s.chars().any(char::is_control)
}

fn name(s: &str, underscore: bool) -> bool {
    let bytes = s.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 64
        && (bytes[0].is_ascii_lowercase() || underscore && bytes[0] == b'_')
        && bytes.iter().all(|b| {
            b.is_ascii_lowercase()
                || b.is_ascii_digit()
                || *b == b'-'
                || underscore && *b == b'_'
        })
}

fn host(s: &str) -> bool {
    s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
        && s.len() <= 253
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b':' | b'-'))
}

impl Config {
    fn valid(&self) -> bool {
        let mut ids = HashSet::new();
        let mut owners = HashSet::new();
        !self.owners.is_empty()
            && self.owners.len() <= 16
            && self.owners.iter().all(|owner| owners.insert(owner))
            && !self.targets.is_empty()
            && self.targets.len() <= 64
            && self.targets.iter().all(|t| {
                name(&t.id, false)
                    && ids.insert(&t.id)
                    && !t.label.trim().is_empty()
                    && t.label.encode_utf16().count() <= 120
                    && !t.label.chars().any(char::is_control)
                    && host(&t.host)
                    && name(&t.user, true)
                    && t.port > 0
                    && path(&t.identity_file)
                    && path(&t.known_hosts_file)
            })
    }

    pub(super) fn allows(&self, owner: &str) -> bool {
        Uuid::parse_str(owner).is_ok_and(|owner| self.owners.contains(&owner))
    }
}

/// Read `HOMELAB_TERMINAL_CONFIG` once at startup.
pub(super) fn load() -> Result<Config, String> {
    let invalid =
        || "The terminal target configuration could not be verified.".to_owned();
    let file = std::env::var("HOMELAB_TERMINAL_CONFIG").map_err(|_| {
        "Set HOMELAB_TERMINAL_CONFIG to the terminal target JSON.".to_owned()
    })?;
    if !path(&file) {
        return Err(invalid());
    }
    let metadata = std::fs::metadata(Path::new(&file)).map_err(|_| invalid())?;
    if !metadata.is_file() || metadata.len() > 256 * 1024 {
        return Err(invalid());
    }
    let bytes = std::fs::read(&file).map_err(|_| invalid())?;
    let config: Config = serde_json::from_slice(&bytes).map_err(|_| invalid())?;
    if !config.valid() {
        return Err(invalid());
    }
    Ok(config)
}
