use super::super::updates::{
    config::{Driver, Target as Connection},
    regex,
};
use super::optional_field;
use crate::{Error, ops::sha256};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashSet};

#[derive(Clone, Copy, PartialEq, Deserialize, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Kind {
    Host,
    Service,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Controller {
    pub connection: String,
    pub vmid: u32,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Recipe {
    pub id: String,
    pub connection: String,
    pub label: String,
    pub impact: String,
    pub kind: Kind,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub restart_reported_services: Option<bool>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub system_bus_profile: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub physical_node: Option<bool>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub home_assistant: Option<bool>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub service: Option<String>,
    pub health: Vec<String>,
    pub worker_independent: bool,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub proxmox: Option<Controller>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub external_reason: Option<String>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub lock_connections: Option<Vec<String>>,
    #[serde(
        default,
        deserialize_with = "optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub preflight: Option<Vec<String>>,
}

fn text(s: &str, max: usize) -> bool {
    !s.is_empty() && s.encode_utf16().count() <= max
}
fn command(cmd: &[String], max: usize) -> bool {
    cmd.len() <= 30
        && cmd.first().is_some_and(|s| s.starts_with('/'))
        && cmd.iter().all(|s| text(s, max) && !s.contains('\0'))
}
impl Recipe {
    /// Only a configured exporter with a known idle check can use the local
    /// post-update path. Worker independence alone says nothing about users.
    pub(super) fn idle_restart(&self) -> bool {
        self.kind == Kind::Service
            && self.worker_independent
            && self.proxmox.is_none()
            && self.home_assistant != Some(true)
            && homelab_versions::targets::monitored_exporter(
                self.service.as_deref(),
                &self.health,
            )
    }

    pub(super) fn main_bus_follow_up(&self, unit: &str) -> bool {
        self.kind == Kind::Host
            && self.id == "main-host"
            && self.connection == "main-apt"
            && self.system_bus_profile.as_deref() == Some("ubuntu-main")
            && self.restart_reported_services == Some(true)
            && self.home_assistant != Some(true)
            && homelab_versions::targets::main_bus_unit(unit)
    }

    /// The worker's own restart uses the independent Proxmox drain and receipt.
    /// All other services without a usage signal need a separate decision.
    pub(super) fn follow_up(&self) -> Result<(), Error> {
        if self.idle_restart()
            || (self.kind == Kind::Service
                && self.proxmox.is_some()
                && !self.worker_independent
                && self.service.as_deref() == Some("homelab-dashboard-worker.service"))
        {
            return Ok(());
        }
        let reason = match self.service.as_deref().unwrap_or_default() {
            "homelab-auth.service" => {
                "Sign-in may be interrupted. Confirm the Auth restart separately."
            }
            unit if unit.starts_with("postgresql")
                || matches!(
                    unit,
                    "homelab-pgbouncer.service" | "valkey-server.service"
                ) =>
            {
                "Database activity requires a separate restart decision."
            }
            unit if unit.starts_with("homelab-mira") => {
                "Review active agent work before confirming this restart."
            }
            "keepalived.service"
            | "AdGuardHome.service"
            | "traefik-edge.service"
            | "docker.service"
            | "containerd.service" => {
                "Connectivity or dependent services may be interrupted. Confirm this restart separately."
            }
            _ => {
                "Service usage cannot be verified. Review and confirm the restart manually."
            }
        };
        Err(Error::precondition(reason))
    }

    fn valid(&self, connections: &[Connection]) -> bool {
        let has = |id: &str| connections.iter().any(|c| c.id == id);
        let ha = self.home_assistant == Some(true);
        regex!(r"^[a-z][a-z0-9-]{0,49}$").is_match(&self.id)
            && text(&self.connection, 64)
            && text(&self.label, 100)
            && text(&self.impact, 500)
            && connections
                .iter()
                .find(|c| c.id == self.connection)
                .is_some_and(|c| matches!(c.driver, Driver::HomeAssistant { .. }) == ha)
            && self.home_assistant != Some(false)
            && (!ha
                || self.kind == Kind::Host
                    && self.proxmox.is_none()
                    && self.physical_node.is_none())
            && (self.kind == Kind::Host) == self.service.is_none()
            && self.service.as_deref().is_none_or(|s| {
                regex!(r"^[a-zA-Z0-9][a-zA-Z0-9_.@-]{0,150}\.service$").is_match(s)
            })
            && (self.restart_reported_services.is_none() || self.kind == Kind::Host)
            && self.system_bus_profile.as_deref().is_none_or(|s| {
                matches!(
                    s,
                    "ubuntu-main"
                        | "debian-sentinel"
                        | "debian-networkd"
                        | "debian-edge"
                        | "debian-mesh"
                )
            })
            && self.physical_node.is_none_or(|v| {
                v && self.kind == Kind::Host
                    && !self.worker_independent
                    && self.proxmox.is_none()
            })
            && command(&self.health, 500)
            && self
                .preflight
                .as_deref()
                .is_none_or(|cmd| command(cmd, 2000))
            && self.external_reason.as_deref().is_none_or(|s| text(s, 500))
            && (self.worker_independent == self.external_reason.is_none())
            && self.proxmox.as_ref().is_none_or(|p| {
                !self.worker_independent
                    && self.connection != p.connection
                    && text(&p.connection, 64)
                    && has(&p.connection)
                    && (100..=999999999).contains(&p.vmid)
            })
            && self
                .lock_connections
                .as_ref()
                .is_none_or(|locks| locks.len() <= 10 && locks.iter().all(|s| has(s)))
    }
    pub fn revision(
        &self,
        connections: &[Connection],
        reported_on: Option<&str>,
    ) -> Result<String, Error> {
        #[derive(Serialize)]
        struct Identity<'a, T: Serialize> {
            target: T,
            connections: Vec<&'a Connection>,
        }
        let mut ids = BTreeSet::from([self.connection.as_str()]);
        ids.extend(self.proxmox.as_ref().map(|p| p.connection.as_str()));
        ids.extend(self.lock_connections.iter().flatten().map(String::as_str));
        let peers = ids
            .iter()
            .map(|id| connections.iter().find(|c| c.id == *id).ok_or_else(invalid))
            .collect::<Result<Vec<_>, _>>()?;
        let bytes = match reported_on {
            Some(host) => serde_json::to_vec(&Identity {
                target: super::discovered::Identity { target: self, host },
                connections: peers,
            })?,
            None => serde_json::to_vec(&Identity {
                target: self,
                connections: peers,
            })?,
        };
        Ok(sha256(&bytes))
    }
}
fn invalid() -> Error {
    Error::precondition("Invalid maintenance configuration or missing update connection.")
}
fn validate(rows: &[Recipe], connections: &[Connection]) -> Result<(), Error> {
    let mut ids = HashSet::new();
    if rows.len() > 100
        || rows
            .iter()
            .any(|r| !r.valid(connections) || !ids.insert(&r.id))
    {
        return Err(invalid());
    }
    Ok(())
}

pub(super) fn load(connections: &[Connection]) -> Result<Vec<Recipe>, Error> {
    let config = std::env::var("HOMELAB_DASHBOARD_MAINTENANCE_TARGETS")
        .unwrap_or_else(|_| "[]".to_owned());
    match std::env::var("HOMELAB_DASHBOARD_MAINTENANCE_PROFILE").as_deref() {
        Err(_) | Ok("") => {
            let rows: Vec<Recipe> =
                serde_json::from_str(&config).map_err(|_| invalid())?;
            validate(&rows, connections)?;
            return Ok(rows);
        }
        Ok("homelab") => (),
        _ => return Err(invalid()),
    }
    static CATALOG: std::sync::LazyLock<Result<Vec<Recipe>, serde_json::Error>> =
        std::sync::LazyLock::new(|| {
            serde_json::from_str(include_str!(
                "../../../../apps/dashboard/config/maintenance-targets.homelab.json"
            ))
        });
    let catalog = CATALOG.as_ref().map_err(|_| invalid())?;
    let ids: Vec<String> = serde_json::from_str(&config).map_err(|_| invalid())?;
    let mut rows = ids
        .iter()
        .map(|id| {
            catalog
                .iter()
                .find(|r| r.id == *id)
                .cloned()
                .ok_or_else(invalid)
        })
        .collect::<Result<Vec<_>, _>>()?;
    if let Some(ha) = catalog.iter().find(|r| r.home_assistant == Some(true))
        && connections
            .iter()
            .any(|c| c.id == ha.connection && c.restarts_vm())
        && !rows
            .iter()
            .any(|r| r.connection == ha.connection || r.id == ha.id)
    {
        rows.push(ha.clone());
    }
    validate(&rows, connections)?;
    Ok(rows)
}
