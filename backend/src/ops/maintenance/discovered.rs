use super::super::updates::regex;
use super::recipe::{Kind, Recipe};
use crate::{Error, ops::sha256};
use serde::ser::{Serialize, SerializeMap, Serializer};

pub(super) fn requires_fresh_ssh(unit: &str) -> bool {
    matches!(unit,"systemd-manager"|"dbus.service") || regex!(r"^(?:ssh|sshd|networking|NetworkManager|systemd-networkd|systemd-resolved|dhcpcd|connman|tailscaled)\.service$").is_match(unit)
}

pub(super) fn recipe(host: &Recipe, unit: &str) -> Result<Recipe, Error> {
    if host.kind != Kind::Host || unit.is_empty() || unit.encode_utf16().count() > 255 {
        return Err(Error::bad("Invalid reported maintenance target."));
    }
    let manager = unit == "systemd-manager";
    let system_bus = unit == "dbus.service";
    let ha = host.home_assistant == Some(true);
    let supported = host.restart_reported_services == Some(true)
        && unit != "dbus-broker.service"
        && if ha {
            regex!(r"^ha:(?:core|supervisor|addon:[a-z0-9][a-z0-9_-]{0,99})$")
                .is_match(unit)
        } else {
            manager
                || regex!(r"^(?:[A-Za-z0-9:_.@-]|\\x[0-9A-Fa-f]{2})+\.service$")
                    .is_match(unit)
        };
    let dependent = requires_fresh_ssh(unit);
    let proxmox = if supported && dependent && !system_bus {
        host.proxmox.clone()
    } else {
        None
    };
    let reason = if unit == "dbus-broker.service" {
        Some(
            "The system-bus recovery recipe supports the classic D-Bus daemon. Schedule host maintenance for this broker.",
        )
    } else if !supported {
        Some(if host.restart_reported_services == Some(true) {
            "This report entry requires manual maintenance."
        } else {
            "This host is configured for observation only."
        })
    } else if proxmox.is_some() {
        Some("Proxmox verifies the service outside this guest.")
    } else {
        None
    };
    let impact=match unit{
        "systemd-manager"=>"Reload the host service manager and verify that Linux clears its restart requirement.".to_owned(),
        "dbus.service"=>"Restart the system bus, reconnect verified clients and check a fresh SSH login.".to_owned(),
        _=>format!("Restart {unit} and verify its recovery on {}.",host.label)
    };
    let digest = sha256(&serde_json::to_vec(&[host.id.as_str(), unit])?);
    Ok(Recipe {
        id: format!("reported-{}", &digest[..48]),
        connection: host.connection.clone(),
        label: unit.to_owned(),
        impact,
        kind: Kind::Service,
        restart_reported_services: None,
        system_bus_profile: if system_bus {
            host.system_bus_profile.clone()
        } else {
            None
        },
        physical_node: None,
        home_assistant: host.home_assistant,
        service: Some(unit.to_owned()),
        worker_independent: supported && proxmox.is_none(),
        proxmox,
        external_reason: reason.map(str::to_owned),
        health: if ha || dependent {
            host.health.clone()
        } else {
            vec![
                "/usr/bin/systemctl".into(),
                "is-active".into(),
                "--".into(),
                unit.to_owned(),
            ]
        },
        preflight: host.preflight.clone().or_else(|| {
            matches!(unit, "ssh.service" | "sshd.service")
                .then(|| vec!["/usr/sbin/sshd".into(), "-t".into()])
        }),
        lock_connections: host.lock_connections.clone(),
    })
}
/// Host-discovered receipts use the field order of the recorded discovery policy.
pub(super) struct Identity<'a> {
    pub target: &'a Recipe,
    pub host: &'a str,
}
impl Serialize for Identity<'_> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let r = self.target;
        let mut m = s.serialize_map(None)?;
        m.serialize_entry("id", &r.id)?;
        m.serialize_entry("connection", &r.connection)?;
        m.serialize_entry("kind", &r.kind)?;
        m.serialize_entry("reportedOn", self.host)?;
        if let Some(v) = r.home_assistant {
            m.serialize_entry("homeAssistant", &v)?;
        }
        if let Some(v) = &r.system_bus_profile {
            m.serialize_entry("systemBusProfile", v)?;
        }
        m.serialize_entry("service", &r.service)?;
        m.serialize_entry("label", &r.label)?;
        m.serialize_entry("impact", &r.impact)?;
        m.serialize_entry("workerIndependent", &r.worker_independent)?;
        if let Some(v) = &r.proxmox {
            m.serialize_entry("proxmox", v)?;
        }
        if let Some(v) = &r.external_reason {
            m.serialize_entry("externalReason", v)?;
        }
        m.serialize_entry("health", &r.health)?;
        if let Some(v) = &r.preflight {
            m.serialize_entry("preflight", v)?;
        }
        if let Some(v) = &r.lock_connections {
            m.serialize_entry("lockConnections", v)?;
        }
        m.end()
    }
}
