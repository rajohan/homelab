//! A calendar scope must mean the same thing in the inbox, on Monitor and
//! on the independent Sentinel. Hosts accept names and times, never caller
//! supplied regexes, arbitrary Alertmanager operations or calendar text.
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

const MAX_NAMES: usize = 256;
const NAME_LIMIT: usize = 200;

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Target {
    #[schemars(length(min = 1, max = NAME_LIMIT), extend("x-maxUtf16Length" = NAME_LIMIT))]
    pub host: String,
    /// Explicitly include all services on this host or supply a non-empty list of exact names.
    pub services: Services,
}

#[derive(Clone, Deserialize, Serialize, JsonSchema, PartialEq)]
#[serde(rename_all = "lowercase", deny_unknown_fields)]
pub enum Services {
    All,
    Only(
        #[schemars(length(min = 1, max = MAX_NAMES), inner(length(min = 1, max = NAME_LIMIT)))]
         Vec<String>,
    ),
}

impl Target {
    pub fn includes(&self, host: &str, service: &str) -> bool {
        self.host == host
            && match &self.services {
                Services::All => true,
                Services::Only(names) => {
                    names.iter().any(|name| unit(name) == unit(service))
                }
            }
    }
}

fn unit(name: &str) -> &str {
    name.strip_suffix(".service").unwrap_or(name)
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Network {
    Gateway,
    Controller,
    Switch,
    AccessPoint,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Window {
    pub start: DateTime<Utc>,
    pub end: DateTime<Utc>,
    pub targets: Vec<Target>,
    pub network: Option<Network>,
}

#[derive(Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Policy {
    pub phone_off: bool,
    pub windows: Vec<Window>,
}

fn exact(s: &str) -> bool {
    !s.is_empty()
        && s.trim() == s
        && s.encode_utf16().count() <= NAME_LIMIT
        && !s.contains(['*', '?'])
        && !s.chars().any(char::is_control)
}

impl Policy {
    /// Validate before replacing a local policy. Expired windows are inert.
    pub fn valid(&self) -> bool {
        self.windows.len() <= 256
            && self.windows.iter().all(|w| {
                w.end > w.start
                    && w.end - w.start <= chrono::Duration::hours(12)
                    && (1..=128).contains(&w.targets.len())
                    && w.targets.iter().all(|target| {
                        exact(&target.host)
                            && match &target.services {
                                Services::All => true,
                                Services::Only(names) => {
                                    (1..=MAX_NAMES).contains(&names.len())
                                        && names.iter().all(|s| exact(s))
                                }
                            }
                    })
            })
    }

    /// Check one of Sentinel's local probes independently, before grouping failures.
    pub fn quiet_probe(&self, now: DateTime<Utc>, probe: &str) -> bool {
        self.windows.iter().any(|w| {
            w.active(now)
                && match w.network {
                    Some(Network::Gateway) => probe != "pve",
                    Some(Network::Switch) => true,
                    Some(_) => false,
                    None => w.targets.iter().any(|t| {
                        if probe == "pve" {
                            t.includes("pve", "pveproxy")
                        } else {
                            t.includes("monitor", probe)
                                || t.includes("monitor", "nginx")
                                || (probe == "grafana"
                                    && t.includes("monitor", "grafana-server"))
                        }
                    }),
                }
        })
    }
}

impl Window {
    pub fn active(&self, now: DateTime<Utc>) -> bool {
        self.start <= now && now < self.end
    }

    /// OR across selectors, AND across the exact label comparisons in each selector.
    pub fn selectors(&self) -> Vec<Selector> {
        if let Some(kind) = self.network {
            return network(kind);
        }
        let mut out = Vec::new();
        for target in &self.targets {
            let host = target.host.as_str();
            let by_host = is("host", host);
            match &target.services {
                Services::All => {
                    out.push(vec![by_host.clone(), independent()]);
                    out.push(vec![
                        is("alertname", "RequiredGuestStopped"),
                        is("name", host),
                    ]);
                }
                Services::Only(services) => {
                    let names: BTreeSet<_> = services
                        .iter()
                        .flat_map(|s| {
                            let id = unit(s);
                            [id.to_owned(), format!("{id}.service")]
                        })
                        .filter(|s| !s.is_empty())
                        .collect();
                    let names: Vec<_> = names.iter().map(String::as_str).collect();
                    if names.is_empty() {
                        continue;
                    }
                    // node_systemd_unit_state identifies units with "name".
                    out.push(vec![
                        by_host.clone(),
                        is("alertname", "CriticalServiceInactive"),
                        some("name", &names),
                    ]);
                    out.push(vec![
                        by_host.clone(),
                        some("service", &names),
                        independent(),
                    ]);
                    out.push(vec![
                        by_host.clone(),
                        is("service", ""),
                        is("name", ""),
                        some("component", &names),
                        independent(),
                    ]);
                    out.push(vec![
                        by_host,
                        is("alertname", "MonitoringComponentUnavailable"),
                        some("job", &names),
                    ]);
                }
            }
            if (target.includes(host, "node-exporter") || target.includes(host, "node"))
                && !matches!(target.services, Services::All)
            {
                out.push(vec![
                    is("host", host),
                    is("alertname", "HostMetricsUnavailable"),
                ]);
                out.push(probes(&[&format!("{host}-exporter-ipv6")]));
            }
            if host == "homeassistant"
                && target.includes(host, "homeassistant")
                && !matches!(target.services, Services::All)
            {
                out.push(vec![
                    is("host", host),
                    is("alertname", "HostMetricsUnavailable"),
                ]);
            }
            if target.includes(host, "alloy")
                || target.includes(host, "homelab-alloy-logs")
            {
                out.push(vec![
                    is("alertname", "LogDeliveryCanaryStale"),
                    is("source_host", host),
                ]);
            }
            let checks = checks(target);
            if !checks.is_empty() {
                out.push(probes(&checks));
            }
        }
        out
    }
}

/// These failures are independent of an expected interruption, even during
/// a whole-host reboot. A global phone preference is separate from maintenance.
fn independent() -> Condition {
    let mut protected = some(
        "alertname",
        &[
            "Watchdog",
            "BackupHistoryNotEstablished",
            "BackupSuccessOverdue",
            "DatabaseBackupNearLimit",
            "GuestMissingFromBackupSelection",
            "NativeBackupTimerDisabled",
            "CertificateExpiresSoon",
            "HomelabDockerCertificateExpiring",
            "MetricsStorageBudgetExceeded",
            "MetricsStorageReadOnly",
            "MetricsStorageSpaceLow",
            "ZFSScrubOverdue",
            "DiskSelfTestOverdue",
            "DiskSelfTestUnsuccessful",
            "DiskSMARTHealthFailed",
            "HDDCommandTimeoutsIncreasing",
            "HDDInterfaceErrorsIncreasing",
            "HDDPendingOrUncorrectableSectors",
            "HDDReallocatedSectors",
            "NVMeCriticalWarning",
            "NVMeEnduranceHigh",
            "NVMeMediaErrors",
            "NVMeSpareCapacityLow",
            "UPSLowBattery",
            "UPSOnBattery",
            "PhysicalDiskTemperatureHigh",
            "ZFSPoolUnhealthy",
            "ZFSRecordedErrors",
            "StorageKernelErrors",
            "FilesystemReadOnly",
            "FilesystemSpaceLow",
            "EdgeSecurityAgentStale",
            "EdgeSecurityBlockNotEnforced",
            "EdgeSecurityDetectorUnavailable",
            "EdgeSecurityListsUnavailable",
            "BackupLatestAttemptFailed",
            "HomelabWorkerJobFailed",
        ],
    );
    protected.exclude = true;
    protected
}

/// Probe labels do not always have a host. Keep these identities in step with
/// scrape.yml. In particular the shared DNS VIP does not belong to either host.
fn checks(t: &Target) -> Vec<&'static str> {
    let catalog: &[(&str, &str, &[&str])] = &[
        ("pve", "pveproxy", &["pve-https", "pve-https-ipv6"]),
        (
            "pbs",
            "proxmox-backup-proxy",
            &["pbs-https", "pbs-https-ipv6"],
        ),
        (
            "homeassistant",
            "homeassistant",
            &["homeassistant-https", "homeassistant-https-ipv6"],
        ),
        (
            "main",
            "code-server",
            &["code-server-https", "code-server-https-ipv6"],
        ),
        (
            "main",
            "homelab-dashboard",
            &["homelab-dashboard-ready", "homelab-dashboard-ready-ipv6"],
        ),
        (
            "edge",
            "homelab-auth",
            &["homelab-auth-ready", "homelab-auth-ready-ipv6"],
        ),
        (
            "monitor",
            "nginx",
            &["monitor-https-ipv4", "monitor-https-ipv6"],
        ),
        (
            "nextcloud",
            "nextcloud",
            &["nextcloud-https", "nextcloud-https-ipv6"],
        ),
        (
            "adguard",
            "AdGuardHome",
            &[
                "adguard-https",
                "adguard-https-ipv6",
                "dns-primary-udp-internal",
                "dns-primary-ipv6-udp-internal",
                "dns-primary-ipv4-tcp-internal",
                "dns-primary-ipv6-tcp-internal",
                "dns-primary-ipv4-internal-aaaa",
                "dns-primary-ipv6-internal-aaaa",
                "doh-primary-tls",
                "doh-primary-ipv6-tls",
            ],
        ),
        (
            "sentinel",
            "AdGuardHome",
            &[
                "sentinel-https",
                "sentinel-https-ipv6",
                "dns-reserve-udp-internal",
                "dns-reserve-ipv6-udp-internal",
                "dns-reserve-ipv4-tcp-internal",
                "dns-reserve-ipv6-tcp-internal",
                "dns-reserve-ipv4-internal-aaaa",
                "dns-reserve-ipv6-internal-aaaa",
                "doh-reserve-tls",
                "doh-reserve-ipv6-tls",
            ],
        ),
    ];
    catalog
        .iter()
        .filter(|(h, s, _)| t.includes(h, s))
        .flat_map(|(_, _, checks)| checks.iter().copied())
        .collect()
}

fn probes(checks: &[&str]) -> Selector {
    vec![
        some(
            "alertname",
            &["ServiceProbeFailed", "ServiceProbeScrapeFailed"],
        ),
        some("check", checks),
    ]
}

fn network(kind: Network) -> Vec<Selector> {
    // A controller update affects management only. A Wi-Fi update must
    // never silence probes for wired hosts. Switch means a configured uplink.
    let mut out = Vec::new();
    if kind == Network::Controller {
        out.push(probes(&["router-https", "router-https-ipv6"]));
    }
    if matches!(kind, Network::Gateway | Network::Switch) {
        // Monitor belongs to the same subnet as Main and Nextcloud.
        // An unreachable exporter on a routed subnet is different from a
        // failed service or bad disk reported by an exporter that answered.
        let routed = [
            "adguard",
            "db",
            "edge",
            "homeassistant",
            "mesh",
            "nas",
            "pbs",
            "pve",
            "sentinel",
        ];
        let mut remote = routed.to_vec();
        if kind == Network::Switch {
            remote.extend(["main", "nextcloud"]);
        }
        let exporters: Vec<_> = remote
            .iter()
            .map(|host| format!("{host}-exporter-ipv6"))
            .collect();
        let mut through_router = vec![
            "internet-https-ipv4",
            "internet-https-ipv6",
            "router-https",
            "router-https-ipv6",
            "dns-vip4-udp-internal",
            "dns-vip4-tcp-internal",
            "dns-vip6-udp-internal",
            "dns-vip6-tcp-internal",
            "dns-vip-public-a",
            "dns-vip-public-aaaa",
            "dns-vip-ipv4-internal-aaaa",
            "dns-vip-ipv6-internal-aaaa",
            "dns-vip6-public-a",
            "dns-vip6-public-aaaa",
            "doh-vip4-tls",
            "doh-vip6-tls",
        ];
        through_router.extend(exporters.iter().map(String::as_str));
        for host in routed.iter().chain(["main", "nextcloud", "monitor"].iter()) {
            // These HTTPS checks go through Edge even for local backends.
            through_router.extend(checks(&Target {
                host: host.to_string(),
                services: Services::All,
            }));
        }
        through_router.sort_unstable();
        through_router.dedup();
        out.extend([
            vec![
                is("alertname", "ServiceProbeFailed"),
                some("check", &through_router),
            ],
            vec![
                is("alertname", "HostMetricsUnavailable"),
                some("host", &remote),
            ],
            vec![
                is("alertname", "MonitoringComponentUnavailable"),
                is("job", "pve"),
                is("host", "pve"),
            ],
            vec![
                is("alertname", "AlertDeliveryFailed"),
                is("host", "monitor"),
            ],
            vec![
                is("alertname", "LogDeliveryCanaryStale"),
                is("host", "monitor"),
                is("source_host", "homeassistant"),
            ],
            vec![
                is("alertname", "RequiredApplicationUnhealthy"),
                is("host", "main"),
                some("service", &["mira-browser-host", "bitmagnet"]),
            ],
            vec![
                is("alertname", "StorageBackgroundJobFailedOrStale"),
                is("host", "nextcloud"),
            ],
        ]);
    }
    out
}

pub type Selector = Vec<Condition>;

#[derive(Clone)]
pub struct Condition {
    name: &'static str,
    names: Vec<String>,
    exclude: bool,
}

fn is(name: &'static str, value: &str) -> Condition {
    some(name, &[value])
}

fn some(name: &'static str, values: &[&str]) -> Condition {
    Condition {
        name,
        names: values.iter().map(|s| (*s).to_owned()).collect(),
        exclude: false,
    }
}

impl Condition {
    pub fn matches<'a>(&self, label: impl FnOnce(&str) -> &'a str) -> bool {
        let value = label(self.name);
        self.names.iter().any(|v| v == value) != self.exclude
    }

    /// Alertmanager anchors RE2 expressions. Quote literal label values with
    /// Go's regexp.QuoteMeta character set, including embedded alternatives.
    pub fn matcher(&self) -> serde_json::Value {
        let regex = self.names.len() > 1;
        let value = if regex {
            self.names
                .iter()
                .map(|v| {
                    let mut out = String::new();
                    for c in v.chars() {
                        if r"\.+*?()|[]{}^$".contains(c) {
                            out.push('\\');
                        }
                        out.push(c);
                    }
                    out
                })
                .collect::<Vec<_>>()
                .join("|")
        } else {
            self.names[0].clone()
        };
        serde_json::json!({"name":self.name,"value":value,"isEqual":!self.exclude,"isRegex":regex})
    }
}
