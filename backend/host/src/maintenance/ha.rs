use super::{Identity, Intent, Result, files, invocation};
use crate::ha::{Guest, Session, maintenance::report};
use serde::Deserialize;
use serde_json::Value;
use std::{path::Path, time::Duration};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Authority {
    guest: Guest,
    tls_server_name: Option<String>,
    pub targets: Vec<Value>,
}

impl Authority {
    pub fn load() -> Result<Self> {
        let path = Path::new("/etc/homelab-updates/maintenance-ha-targets.json");
        files::trusted_ancestors(path)?;
        let policy: Self = serde_json::from_slice(&files::read(path, 512_000)?)?;
        Session::new(policy.guest.clone(), Duration::from_secs(1))?;
        if policy
            .tls_server_name
            .as_deref()
            .is_some_and(|s| !crate::ha::valid_hostname(s))
        {
            return Err("invalid_ha_tls_name".into());
        }
        Ok(policy)
    }

    async fn view(&self, unit: Option<&str>) -> Result<(Session, Value, Identity)> {
        let session = Session::new(self.guest.clone(), Duration::from_secs(40))?;
        let view = report(&session, unit).await?;
        let boot_id = Uuid::parse_str(view["bootId"].as_str().ok_or("unknown_ha_boot")?)?;
        let invocation_id = view["invocationId"]
            .as_str()
            .filter(|s| invocation(s))
            .map(str::to_owned);
        if unit.is_some() && (view["active"] != "active" || invocation_id.is_none()) {
            return Err("inactive_ha_component".into());
        }
        Ok((
            session,
            view,
            Identity {
                boot_id,
                invocation_id,
            },
        ))
    }
    pub async fn prepare(&self, req: &Intent, unit: Option<&str>) -> Result<Value> {
        let (_, view, identity) = self.view(unit).await?;
        if identity != req.expected() {
            return Err("maintenance_identity_changed".into());
        }
        if req.required_only && (unit.is_none() || view["serviceRestartRequired"] != true)
        {
            return Err("no_longer_required".into());
        }
        Ok(Value::Null)
    }
    pub async fn dispatch(&self, unit: Option<&str>) -> Result<()> {
        let session = Session::new(self.guest.clone(), Duration::from_secs(85))?;
        session.verify_guest().await?;
        let args = match unit {
            None => vec!["host", "reboot"],
            Some("ha:core") => vec!["core", "restart"],
            Some("ha:supervisor") => vec!["supervisor", "restart"],
            Some(s) => vec![
                "apps",
                "restart",
                s.strip_prefix("ha:addon:")
                    .filter(|s| crate::ha::valid_slug(s))
                    .ok_or("invalid_ha_service")?,
            ],
        };
        session.cli(&args).await?;
        Ok(())
    }
    pub async fn recovered(&self, req: &Intent, unit: Option<&str>) -> Result<Identity> {
        let (session, view, identity) = self.view(unit).await?;
        let changed = if unit.is_some() {
            identity.boot_id == req.boot_id
                && identity.invocation_id != req.invocation_id
                && (!(req.was_required || req.required_only)
                    || view["serviceRestartRequired"] == false)
        } else {
            identity.boot_id != req.boot_id
                && (!req.was_required || view["rebootRequired"] == false)
        };
        if !changed || view["health"] != true {
            return Err("restart_unconfirmed".into());
        }
        if unit.is_none() || unit == Some("ha:core") {
            session.core_ready(self.tls_server_name.as_deref()).await?;
        }
        Ok(identity)
    }
}
