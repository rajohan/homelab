use crate::{
    Error,
    ops::{
        sha256,
        updates::{
            config::{self, Target as Connection},
            regex,
        },
    },
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Service {
    pub name: String,
    pub app: String,
}
#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub id: String,
    pub label: String,
    pub connection: String,
    pub project: String,
    directory: String,
    compose_file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    compose_source: Option<String>,
    state_directory: String,
    compose_command: Vec<String>,
    backup_command: Vec<String>,
    migrate_command: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    environment_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub browser_config_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub local_code_config_file: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    browser_proxy_units: Option<Vec<String>>,
    pub mira: bool,
    pub services: Vec<Service>,
    pub units: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub auth: Option<Box<Recipe>>,
}
fn invalid() -> Error {
    Error::precondition(
        "Check the release deployment targets and their registered connections.",
    )
}
pub(super) fn identifier(s: &str) -> bool {
    regex!(r"^[a-z][a-z0-9-]{0,49}\z").is_match(s)
}
fn path(s: &str) -> bool {
    (2..=1024).contains(&s.len())
        && regex!(r"^/[a-zA-Z0-9_./-]+\z").is_match(s)
        && !s.split('/').any(|part| matches!(part, "." | ".."))
}
impl Recipe {
    pub(super) fn executor(&self) -> Option<&str> {
        if !self.mira {
            return None;
        }
        let mut matches = self
            .services
            .iter()
            .filter(|s| s.app == "mira")
            .map(|s| s.name.as_str());
        let first = matches.next()?;
        if matches.next().is_none() {
            Some(first)
        } else {
            self.services
                .iter()
                .find(|s| s.app == "mira" && s.name == "mira")
                .map(|s| s.name.as_str())
        }
    }
    fn validate(&self, connections: &[Connection], auth: bool) -> Result<(), Error> {
        let files = [
            Some(&self.compose_file),
            self.environment_file.as_ref(),
            self.browser_config_file.as_ref(),
            self.local_code_config_file.as_ref(),
        ]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>();
        let valid_units = |units: &[String]| {
            units.iter().all(|s| {
                regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.@-]{0,150}\.service\z").is_match(s)
            }) && units.iter().collect::<HashSet<_>>().len() == units.len()
        };
        let commands = [
            &self.compose_command,
            &self.backup_command,
            &self.migrate_command,
        ];
        if !identifier(&self.id)
            || !(1..=100).contains(&self.label.encode_utf16().count())
            || !connections.iter().any(|c| c.id == self.connection)
            || !regex!(r"^[a-z0-9][a-z0-9_-]{0,63}\z").is_match(&self.project)
            || !path(&self.directory)
            || self
                .compose_source
                .as_deref()
                .is_some_and(|s| !identifier(s))
            || !path(&self.state_directory)
            || files
                .iter()
                .any(|f| !path(f) || f.starts_with(&format!("{}/", self.state_directory)))
            || files.iter().collect::<HashSet<_>>().len() != files.len()
            || !self
                .compose_file
                .starts_with(&format!("{}/", self.directory))
            || commands.iter().any(|c| {
                !(1..=40).contains(&c.len())
                    || !c[0].starts_with('/')
                    || c.iter().any(|s| {
                        s.is_empty()
                            || s.encode_utf16().count() > 2048
                            || s.contains(['\0', '\r', '\n'])
                    })
            })
            || !(1..=16).contains(&self.units.len())
            || !valid_units(&self.units)
            || !(1..=16).contains(&self.services.len())
            || self
                .services
                .iter()
                .map(|s| &s.name)
                .collect::<HashSet<_>>()
                .len()
                != self.services.len()
            || self.services.iter().any(|s| {
                !regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}\z").is_match(&s.name)
                    || if auth {
                        s.app != "auth"
                    } else {
                        !matches!(
                            s.app.as_str(),
                            "dashboard" | "mira" | "mira-browser-proxy"
                        )
                    }
            })
            || (auth
                && (self.mira
                    || self.auth.is_some()
                    || self.browser_config_file.is_some()
                    || self.local_code_config_file.is_some()
                    || self.browser_proxy_units.is_some()))
            || (!auth && !self.services.iter().any(|s| s.app == "dashboard"))
            || (self.mira && self.executor().is_none())
            || (self.browser_config_file.is_some()
                && (!self.mira
                    || !self.services.iter().any(|s| s.app == "mira-browser-proxy")))
            || (self.local_code_config_file.is_some()
                && self.browser_config_file.is_none())
            || self.browser_proxy_units.as_ref().is_some_and(|v| {
                self.browser_config_file.is_none()
                    || !(1..=7).contains(&v.len())
                    || v.len() >= self.units.len()
                    || !valid_units(v)
                    || v.iter().any(|u| !self.units.contains(u))
            })
            || serde_json::to_vec(self)?.len() > 16_384
        {
            return Err(invalid());
        }
        if let Some(child) = self.auth.as_deref() {
            if child.id == self.id || child.connection == self.connection {
                return Err(invalid());
            }
            child.validate(connections, true)?;
        }
        Ok(())
    }
    pub(super) fn revision(&self, connections: &[Connection]) -> Result<String, Error> {
        let connection = |r: &Recipe| {
            connections
                .iter()
                .find(|c| c.id == r.connection)
                .ok_or_else(invalid)
        };
        // The established consent hash uses schema field order (including connection defaults).
        #[derive(Serialize)]
        struct Single<'a> {
            target: &'a Recipe,
            connection: &'a Connection,
        }
        #[derive(Serialize)]
        struct Paired<'a> {
            target: &'a Recipe,
            authorities: [&'a Connection; 2],
        }
        let bytes = if let Some(auth) = self.auth.as_deref() {
            serde_json::to_vec(&Paired {
                target: self,
                authorities: [connection(auth)?, connection(self)?],
            })?
        } else {
            serde_json::to_vec(&Single {
                target: self,
                connection: connection(self)?,
            })?
        };
        Ok(sha256(&bytes))
    }
}
pub(super) struct Deployment {
    pub sources: Vec<String>,
    pub targets: Vec<Recipe>,
    pub connections: Vec<Connection>,
}
impl Deployment {
    pub fn connection(&self, target: &Recipe) -> Result<&Connection, Error> {
        self.connections
            .iter()
            .find(|c| c.id == target.connection)
            .ok_or_else(invalid)
    }
    pub fn resource_keys(&self, target: &Recipe) -> Result<Vec<String>, Error> {
        Ok(self.connection(target)?.resource_keys())
    }
    pub fn load() -> Result<Self, Error> {
        let updates = config::load()?;
        let sources = updates.source_ids();
        let connections = updates.targets;
        let raw = std::env::var("HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS")
            .unwrap_or_else(|_| "[]".into());
        let targets: Vec<Recipe> = serde_json::from_str(&raw).map_err(|_| invalid())?;
        if targets.len() > 5
            || targets.iter().map(|t| &t.id).collect::<HashSet<_>>().len()
                != targets.len()
        {
            return Err(invalid());
        }
        for target in &targets {
            target.validate(&connections, false)?;
        }
        Ok(Self {
            sources,
            targets,
            connections,
        })
    }
    pub fn target(&self, id: &str) -> Result<&Recipe, Error> {
        self.targets
            .iter()
            .find(|t| t.id == id)
            .ok_or_else(|| Error::missing("Deployment is not configured."))
    }
}
