use super::{Driver, Environment, Target, port};
use serde::{Deserialize, de::Error as _};
use std::collections::{HashMap, HashSet};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Registry {
    connections: Vec<Connection>,
    targets: Vec<Entry>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Connection {
    id: String,
    host: String,
    user: String,
    #[serde(default = "port")]
    port: u16,
    identity_file: String,
    known_hosts_file: String,
    #[serde(default)]
    sudo: bool,
    #[serde(default)]
    projects: Vec<ComposeProject>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ComposeProject {
    name: String,
    directory: String,
    file: String,
    environment: Option<Environment>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    id: String,
    label: String,
    source: String,
    connection: String,
    driver: Driver,
}

/// Resolve the whole deployment registry before selecting any host's targets.
/// Approvals and leases depend on the resolved endpoint, never on a profile name.
pub fn parse_registry(raw: &str) -> serde_json::Result<Vec<Target>> {
    let registry: Registry = serde_json::from_str(raw)?;
    if registry.targets.len() > 100 || registry.connections.len() > registry.targets.len()
    {
        return Err(serde_json::Error::custom("Invalid registry size"));
    }
    let mut connections = HashMap::new();
    let mut projects = HashMap::new();
    for c in &registry.connections {
        if c.id.trim().is_empty() || connections.insert(&c.id, c).is_some() {
            return Err(serde_json::Error::custom("Invalid connection ID"));
        }
        for p in &c.projects {
            if p.name.trim().is_empty() || projects.insert((&c.id, &p.name), p).is_some()
            {
                return Err(serde_json::Error::custom("Invalid Compose project"));
            }
        }
    }
    let mut used = HashSet::new();
    let mut used_projects = HashSet::new();
    let mut ids = HashSet::new();
    let mut targets = Vec::with_capacity(registry.targets.len());
    for mut entry in registry.targets {
        if !ids.insert(entry.id.clone()) {
            return Err(serde_json::Error::custom("Duplicate target ID"));
        }
        let c = connections
            .get(&entry.connection)
            .ok_or_else(|| serde_json::Error::custom("Unknown connection"))?;
        used.insert(&c.id);
        if let Driver::Docker {
            project,
            directory,
            file,
            environment,
            ..
        } = &mut entry.driver
        {
            let profile = projects
                .get(&(&c.id, &*project))
                .ok_or_else(|| serde_json::Error::custom("Unknown Compose project"))?;
            used_projects.insert((&c.id, &profile.name));
            directory.clone_from(&profile.directory);
            file.clone_from(&profile.file);
            environment.clone_from(&profile.environment);
        }
        targets.push(Target {
            id: entry.id,
            label: entry.label,
            source: entry.source,
            host: c.host.clone(),
            user: c.user.clone(),
            port: c.port,
            identity_file: c.identity_file.clone(),
            known_hosts_file: c.known_hosts_file.clone(),
            sudo: c.sudo,
            driver: entry.driver,
        });
    }
    if used.len() != connections.len() {
        return Err(serde_json::Error::custom("Unused connection"));
    }
    if used_projects.len() != projects.len() {
        return Err(serde_json::Error::custom("Unused Compose project"));
    }
    Ok(targets)
}
