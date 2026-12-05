use super::super::updates::regex;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use uuid::Uuid;

fn present<'de, T: Deserialize<'de>, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "lowercase")]
pub(super) enum Active {
    Active,
    Inactive,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Evidence {
    NotInstalled,
    CheckFailed,
    Measured,
}
#[derive(Clone, Copy, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub(super) enum ServiceEvidence {
    Stopped,
    NotInstalled,
    CheckFailed,
    Measured,
}
impl From<Evidence> for ServiceEvidence {
    fn from(e: Evidence) -> Self {
        match e {
            Evidence::NotInstalled => Self::NotInstalled,
            Evidence::CheckFailed => Self::CheckFailed,
            Evidence::Measured => Self::Measured,
        }
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(super) enum Bus {
    Qualified,
    Network,
    Ups,
    Workloads,
    Implementation,
    UnitPolicy,
    Clients,
    Login,
    Inhibitors,
    Sessions,
    Unavailable,
}
impl Bus {
    pub fn reason(&self) -> Option<&'static str> {
        Some(match self {
            Self::Qualified => return None,
            Self::Network => {
                "The host could not verify its default gateway or an uncached dashboard DNS lookup."
            }
            Self::Ups => {
                "Sentinel could not verify mains power and a connected UPS monitor."
            }
            Self::Workloads => {
                "The host could not confirm its Docker workload or package maintenance prerequisites."
            }
            Self::Implementation => {
                "This system bus implementation has no qualified online restart recipe."
            }
            Self::UnitPolicy => {
                "Restarting the bus would affect other systemd units or violate their restart policy."
            }
            Self::Clients => {
                "Other connected clients need a recovery plan before the system bus can restart."
            }
            Self::Login => {
                "The login manager's bus ownership and session interface could not be confirmed."
            }
            Self::Inhibitors => {
                "The login manager has active system inhibitors. Wait for their owners to release them."
            }
            Self::Sessions => {
                "Other login sessions are active. Wait until the host is unattended."
            }
            Self::Unavailable => {
                "The system-bus recovery preflight could not be verified. Refresh the host or schedule manual maintenance."
            }
        })
    }
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Unit {
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub required: Option<Option<bool>>,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub label: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub active: Option<Option<Active>>,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    healthy: Option<bool>,
    pub unit: String,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub aliases: Option<Vec<String>>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub invocation_id: Option<String>,
    pub restartable: bool,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub bus_recovery: Option<Bus>,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub backup_active: Option<bool>,
}
impl Unit {
    pub fn matches(&self, name: &str) -> bool {
        self.unit == name || self.aliases.iter().flatten().any(|s| s == name)
    }
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Fleet {
    pub evidence: Evidence,
    pub services: Vec<Unit>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Observation {
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub fleet: Option<Fleet>,
    #[serde(
        default,
        deserialize_with = "super::optional_field",
        skip_serializing_if = "Option::is_none"
    )]
    pub canonical_unit: Option<String>,
    #[serde(
        default,
        deserialize_with = "present",
        skip_serializing_if = "Option::is_none"
    )]
    pub service_evidence: Option<Option<ServiceEvidence>>,
    pub boot_id: Uuid,
    #[serde(deserialize_with = "Option::deserialize")]
    pub active: Option<Active>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub invocation_id: Option<String>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub reboot_required: Option<bool>,
    #[serde(deserialize_with = "Option::deserialize")]
    pub service_restart_required: Option<bool>,
    pub health: bool,
}
fn unit_name(s: &str) -> bool {
    !s.is_empty() && s.encode_utf16().count() <= 255
}
pub(super) fn invocation(s: &str) -> bool {
    regex!(r"^[a-f0-9]{32}$").is_match(s)
}
impl Observation {
    pub fn parse(v: &Value) -> Option<Self> {
        let o: Self = serde_json::from_value(v.clone()).ok()?;
        if o.canonical_unit.as_deref().is_some_and(|s| !unit_name(s))
            || o.invocation_id.as_deref().is_some_and(|s| !invocation(s))
            || o.fleet.as_ref().is_some_and(|fleet| {
                fleet.services.len() > 1024
                    || fleet.services.iter().any(|u| {
                        !unit_name(&u.unit)
                            || u.label.as_deref().is_some_and(|s| {
                                s.is_empty() || s.encode_utf16().count() > 160
                            })
                            || u.aliases.as_ref().is_some_and(|a| {
                                a.len() > 64 || a.iter().any(|s| !unit_name(s))
                            })
                            || u.invocation_id.as_deref().is_some_and(|s| !invocation(s))
                    })
            })
        {
            return None;
        }
        Some(o)
    }
    pub fn without_fleet(&self) -> Self {
        Self {
            fleet: None,
            canonical_unit: self.canonical_unit.clone(),
            service_evidence: self.service_evidence,
            boot_id: self.boot_id,
            active: self.active,
            invocation_id: self.invocation_id.clone(),
            reboot_required: self.reboot_required,
            service_restart_required: self.service_restart_required,
            health: self.health,
        }
    }
}

pub(super) struct Sample {
    pub current: Option<Observation>,
    pub captured: String,
    pub at: DateTime<Utc>,
    pub fresh: bool,
    previous: Option<(Observation, String)>,
}
impl Sample {
    pub fn from_snapshot(
        value: &Value,
        hash: &str,
        captured: String,
        at: DateTime<Utc>,
        fresh: bool,
    ) -> Option<Self> {
        if value["configuration"] != hash {
            return None;
        }
        let current = Observation::parse(&value["observation"]);
        let previous = (|| {
            let p = &value["lastMeasured"];
            let stamp = p["capturedAt"].as_str()?;
            DateTime::parse_from_rfc3339(stamp).ok()?;
            let o = Observation::parse(&p["observation"])?;
            if current.as_ref().is_some_and(|c| c.boot_id != o.boot_id) {
                return None;
            }
            Some((o, stamp.to_owned()))
        })();
        Some(Self {
            current,
            captured,
            at,
            fresh,
            previous,
        })
    }
    pub fn measured(&self) -> Option<(&Observation, &Fleet, &str, bool)> {
        for (o, stamp, fresh) in self
            .current
            .iter()
            .map(|o| (o, self.captured.as_str(), self.fresh))
            .chain(self.previous.iter().map(|(o, s)| (o, s.as_str(), false)))
        {
            if let Some(fleet) = &o.fleet
                && fleet.evidence == Evidence::Measured
            {
                return Some((o, fleet, stamp, fresh));
            }
        }
        None
    }
}
