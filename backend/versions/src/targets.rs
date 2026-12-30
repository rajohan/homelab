//! The update targets of the dashboard, shared with the host tool: the worker sends the
//! hash of a target and the host looks the same target up in its own copy of the registry.
pub mod ha;
mod registry;
pub use registry::parse_registry;
use serde::{Deserialize, Serialize};

/// Network and manager units that need the controller when one is configured.
/// The system bus instead uses the host's local recovery procedure.
pub fn network_unit(s: &str) -> bool {
    matches!(
        s,
        "ssh.service"
            | "sshd.service"
            | "networking.service"
            | "NetworkManager.service"
            | "systemd-networkd.service"
            | "systemd-resolved.service"
            | "dhcpcd.service"
            | "connman.service"
            | "tailscaled.service"
            | "systemd-manager"
    )
}

/// The UDP receiver is a long-running instance of the host tool itself.
pub const UNIFI_RECEIVER: &str = "homelab-unifi-threats.service";

/// Match the registered inspection recipe on both sides of a local restart.
pub fn monitor_receiver(host: &str, connection: &str, unit: &str) -> bool {
    host == "monitor-host" && connection == "monitor-apt" && unit == UNIFI_RECEIVER
}

/// The only discovered units covered by Main's unattended system bus recovery.
pub fn main_bus_unit(unit: &str) -> bool {
    matches!(
        unit,
        "dbus.service"
            | "networkd-dispatcher.service"
            | "polkit.service"
            | "unattended-upgrades.service"
    )
}

/// Systemd uses 128-bit, lower-case invocation IDs. All-zero means no instance.
pub fn valid_invocation(s: &str) -> bool {
    s.len() == 32
        && s.bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
        && s.bytes().any(|c| c != b'0')
}

/// Both sides of an idle restart require the reviewed service and the complete
/// health probe. A different command mentioning the same URL is not equivalent.
pub fn monitored_exporter(unit: Option<&str>, health: &[String]) -> bool {
    unit == Some("node-exporter.service")
        && health
            == [
                "/usr/bin/curl",
                "--fail",
                "--silent",
                "--show-error",
                "--max-time",
                "5",
                "--output",
                "/dev/null",
                "http://127.0.0.1:9100/metrics",
            ]
}

fn port() -> u16 {
    22
}
fn sha256(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    hex::encode(Sha256::digest(bytes))
}
/// A fully resolved registry entry. Its serialized form determines the approved revision.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub id: String,
    pub label: String,
    pub source: String,
    pub host: String,
    pub user: String,
    pub port: u16,
    pub identity_file: String,
    pub known_hosts_file: String,
    pub sudo: bool,
    pub driver: Driver,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Environment {
    pub command: Vec<String>,
    pub variables: Vec<String>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "kebab-case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum Driver {
    Apt,
    HomeAssistant {
        vmid: u16,
        guest: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tls_server_name: Option<String>,
        item: String,
    },
    Docker {
        name: String,
        project: String,
        service: String,
        // The registry resolves these fields from the connection's Compose project.
        // Keep them in the serialized recipe so the host and approvals cover them.
        #[serde(skip_deserializing)]
        directory: String,
        #[serde(skip_deserializing)]
        file: String,
        image_file: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        tracking_tag: Option<String>,
        #[serde(skip_serializing_if = "Option::is_none")]
        namespace_dependents: Option<Vec<String>>,
        #[serde(skip_serializing_if = "Option::is_none")]
        health_checks: Option<Vec<Vec<String>>>,
        #[serde(skip_deserializing, skip_serializing_if = "Option::is_none")]
        environment: Option<Environment>,
    },
    Native {
        item: String,
        release: String,
        recipe: Recipe,
        health: Vec<String>,
    },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Link {
    pub path: String,
    pub member: String,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(untagged, deny_unknown_fields)]
pub enum Recipe {
    Tool {
        application: String,
        directory: String,
        inventory: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        wrapper: Option<String>,
        links: Vec<Link>,
    },
    Component {
        application: String,
        component: String,
        binary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
    },
    Binary {
        application: String,
        binary: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        service: Option<String>,
    },
    Exporter {
        application: String,
        directory: String,
        service: String,
    },
    /// Nextcloud, or with `nextcloud-app` the apps it installed from its app store.
    Nextcloud {
        application: String,
        directory: String,
        php: String,
        user: String,
    },
    /// A program its vendor ships as a Debian package outside any APT repository.
    Package {
        application: String,
        package: String,
        service: String,
    },
    /// A Raspberry Pi's bootloader, which `updater` stages from the images in its APT
    /// package.
    Bootloader {
        application: String,
        updater: String,
    },
}
impl Target {
    pub fn home_assistant_update(&self) -> Option<ha::Update> {
        let Driver::HomeAssistant { item, .. } = &self.driver else {
            return None;
        };
        ha::Update::configured(item)
    }
    pub fn restarts_vm(&self) -> bool {
        self.home_assistant_update() == Some(ha::Update::OperatingSystem)
    }
    pub fn revision(&self) -> String {
        sha256(&serde_json::to_vec(self).expect("target serialization"))
    }
    pub fn address(&self) -> String {
        let host = self.host.to_ascii_lowercase();
        if let Driver::HomeAssistant { vmid, .. } = &self.driver {
            format!("{host}/qemu/{vmid}")
        } else {
            host
        }
    }
    /// Jobs can share a queue lock even when different SSH ports route to different guests.
    pub fn same_endpoint(&self, other: &Target) -> bool {
        self.port == other.port && self.address() == other.address()
    }
    pub fn sole_endpoint_for_source(&self, targets: &[Target]) -> bool {
        targets
            .iter()
            .filter(|t| t.source == self.source)
            .all(|t| t.same_endpoint(self))
    }
    pub fn host_key(&self) -> String {
        let address = self.address();
        let endpoint = if self.port == port() {
            address
        } else {
            format!("{address}:{}", self.port)
        };
        format!("host:{}", sha256(endpoint.as_bytes()))
    }
    pub fn resource_keys(&self) -> Vec<String> {
        let mut keys = vec![
            format!("updates:{}", self.source),
            format!("host:{}", sha256(self.host.to_ascii_lowercase().as_bytes())),
        ];
        if matches!(self.driver, Driver::HomeAssistant { .. }) {
            keys.push(format!("host:{}", sha256(self.address().as_bytes())));
        }
        keys
    }
    /// Whether the target can have an automatic policy. In Home Assistant that is Core
    /// and what Homelab itself publishes with a checksum: its cards, programs and app.
    /// Supervisor picks the release of the others when it installs.
    pub fn policy(&self) -> bool {
        !matches!(self.driver, Driver::HomeAssistant { .. })
            || matches!(
                self.home_assistant_update(),
                Some(ha::Update::Core | ha::Update::Checksummed)
            )
    }
    pub fn digest_policy(&self) -> bool {
        matches!(&self.driver,Driver::Docker{tracking_tag,..} if tracking_tag.as_deref().unwrap_or("latest")=="latest")
    }
    pub fn latest(&self) -> bool {
        self.home_assistant_update() == Some(ha::Update::Latest)
    }
}
