use super::*;
use std::net::{IpAddr, Ipv4Addr};
#[derive(Serialize, Deserialize, PartialEq)]
pub(super) enum Health {
    Headless,
    Main {
        device: String,
        gateway: Ipv4Addr,
        docker: String,
    },
    Sentinel {
        device: String,
        gateway: Ipv4Addr,
        source: Ipv4Addr,
        ups: BTreeSet<IpAddr>,
    },
    Networkd {
        device: String,
        gateway: Ipv4Addr,
    },
}
impl Health {
    pub fn covers(&self, before: &Self) -> bool {
        match (self, before) {
            (
                Self::Sentinel {
                    device,
                    gateway,
                    source,
                    ups,
                },
                Self::Sentinel {
                    device: d,
                    gateway: g,
                    source: s,
                    ups: u,
                },
            ) => device == d && gateway == g && source == s && u.is_subset(ups),
            _ => self == before,
        }
    }
}
impl Profile {
    pub(super) fn clients(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Self::Debian => &[],
            Self::Main => &[
                ("systemd-networkd.service", "org.freedesktop.network1"),
                ("systemd-resolved.service", "org.freedesktop.resolve1"),
                ("polkit.service", "org.freedesktop.PolicyKit1"),
                ("ModemManager.service", "org.freedesktop.ModemManager1"),
                ("udisks2.service", "org.freedesktop.UDisks2"),
                ("upower.service", "org.freedesktop.UPower"),
                ("networkd-dispatcher.service", ""),
                ("snapd.service", ""),
                ("unattended-upgrades.service", ""),
                ("docker.service", ""),
                // APT starts it after every installation and it quits after five
                // idle minutes, which is when a post-update restart arrives.
                ("packagekit.service", "org.freedesktop.PackageKit"),
            ],
            Self::Sentinel => &[
                ("NetworkManager.service", "org.freedesktop.NetworkManager"),
                ("nut-monitor.service", ""),
                ("polkit.service", "org.freedesktop.PolicyKit1"),
                ("wpa_supplicant.service", "fi.w1.wpa_supplicant1"),
                ("nordvpnd.service", ""),
                ("systemd-timesyncd.service", "org.freedesktop.timesync1"),
                ("avahi-daemon.service", "org.freedesktop.Avahi"),
                ("bluetooth.service", "org.bluez"),
            ],
            // A Debian 13 guest as it is installed here: systemd's own network,
            // resolver and clock services, and the unattended-upgrades shutdown helper.
            Self::Networkd => &[
                ("systemd-networkd.service", "org.freedesktop.network1"),
                ("systemd-resolved.service", "org.freedesktop.resolve1"),
                ("systemd-timesyncd.service", "org.freedesktop.timesync1"),
                ("unattended-upgrades.service", ""),
            ],
            // The same guest with Docker, which keeps running without the bus.
            Self::Edge => &[
                ("systemd-networkd.service", "org.freedesktop.network1"),
                ("systemd-resolved.service", "org.freedesktop.resolve1"),
                ("systemd-timesyncd.service", "org.freedesktop.timesync1"),
                ("unattended-upgrades.service", ""),
                ("docker.service", ""),
            ],
            // The same guest with the NordVPN daemon and its socket.
            Self::Mesh => &[
                ("systemd-networkd.service", "org.freedesktop.network1"),
                ("systemd-resolved.service", "org.freedesktop.resolve1"),
                ("systemd-timesyncd.service", "org.freedesktop.timesync1"),
                ("unattended-upgrades.service", ""),
                ("nordvpnd.service", ""),
            ],
        }
    }
    pub(super) fn required(self) -> &'static [&'static str] {
        match self {
            Self::Debian => &[],
            Self::Main | Self::Networkd | Self::Edge | Self::Mesh => {
                &["systemd-networkd.service", "systemd-resolved.service"]
            }
            Self::Sentinel => &["NetworkManager.service", "nut-monitor.service"],
        }
    }
    pub(super) async fn policies(self, connected: &Names) -> Result<Names> {
        let mut aux = Names::new();
        if self == Self::Debian {
            return Ok(aux);
        }
        system::package_locks()?;
        for unit in connected {
            if matches!(self, Self::Main | Self::Edge) && unit == "docker.service" {
                continue;
            }
            let allowed: &[&str] = match (self, unit.as_str()) {
                (Self::Main, "polkit.service") => &["ModemManager.service"],
                (
                    Self::Main | Self::Networkd | Self::Edge | Self::Mesh,
                    "systemd-networkd.service",
                ) => &[
                    "systemd-networkd-wait-online.service",
                    "systemd-networkd-persistent-storage.service",
                ],
                (Self::Sentinel, "NetworkManager.service") => {
                    &["NetworkManager-wait-online.service"]
                }
                (Self::Sentinel | Self::Mesh, "nordvpnd.service") => &["nordvpnd.socket"],
                _ => &[],
            };
            policy(unit, allowed).await?;
            if matches!(self, Self::Sentinel | Self::Mesh) {
                for &dependent in allowed {
                    policy(
                        dependent,
                        if dependent == "nordvpnd.socket" {
                            &["nordvpnd.service"]
                        } else {
                            &[]
                        },
                    )
                    .await?;
                    if properties(dependent, &["ActiveState"]).await?["ActiveState"]
                        == "active"
                    {
                        aux.insert(dependent.into());
                    }
                }
            }
        }
        Ok(aux)
    }
    pub(super) async fn health(self) -> Result<Health> {
        if self == Self::Debian {
            return Ok(Health::Headless);
        }
        let (device, gateway) = uplink().await.map_err(|_| "network")?;
        let gw = gateway.to_string();
        run("/usr/bin/ping", &["-n", "-I", &device, "-c1", "-W2", &gw])
            .await
            .map_err(|_| "network")?;
        if self != Self::Sentinel {
            let link: Value = serde_json::from_str(
                &run(
                    "/usr/bin/networkctl",
                    &["status", "--json=short", "--", &device],
                )
                .await
                .map_err(|_| "network")?,
            )?;
            require(
                link["Name"] == device && link["OperationalState"] == "routable",
                "network",
            )?;
            let answer = run(
                "/usr/bin/resolvectl",
                &[
                    "query",
                    "--cache=no",
                    "--synthesize=no",
                    "--zone=no",
                    // systemd 257 refuses this flag for a record lookup. The name
                    // is fully qualified, so no search domain applies either way.
                    if self == Self::Main {
                        "--search=no"
                    } else {
                        "--search=yes"
                    },
                    "--protocol=dns",
                    "--type=A",
                    "--legend=no",
                    "dashboard.home.rajohan.no.",
                ],
            )
            .await
            .map_err(|_| "network")?;
            require(
                answer.lines().any(|line| {
                    let mut f = line.split_whitespace();
                    matches!(
                        f.next(),
                        Some("dashboard.home.rajohan.no." | "dashboard.home.rajohan.no")
                    ) && f.next() == Some("IN")
                        && f.next() == Some("A")
                        && f.next().is_some_and(|v| v.parse::<Ipv4Addr>().is_ok())
                }),
                "network",
            )?;
            if matches!(self, Self::Networkd | Self::Mesh) {
                return Ok(Health::Networkd { device, gateway });
            }
            let dock =
                properties("docker.service", &["ActiveState", "InvocationID"]).await?;
            require(
                dock["ActiveState"] == "active"
                    && invocation(&dock["InvocationID"])
                    && properties("firewalld.service", &["LoadState"]).await?["LoadState"]
                        == "not-found"
                    && run(
                        "/usr/bin/docker",
                        &[
                            "info",
                            "--format",
                            "{{.LiveRestoreEnabled}} {{.Swarm.LocalNodeState}}",
                        ],
                    )
                    .await
                    .map_err(|_| "workloads")?
                        // Edge runs Docker without live restore. Its daemon is never
                        // restarted here and must still be the same one afterwards.
                        == if self == Self::Main {
                            "true inactive"
                        } else {
                            "false inactive"
                        },
                "workloads",
            )?;
            return Ok(Health::Main {
                device,
                gateway,
                docker: dock["InvocationID"].clone(),
            });
        }
        let status = run(
            "/usr/bin/nmcli",
            &["-g", "GENERAL.STATE", "device", "show", &device],
        )
        .await
        .map_err(|_| "network")?;
        let route = route(&["get", &gw]).await.map_err(|_| "network")?;
        let source = route["prefsrc"]
            .as_str()
            .and_then(|s| s.parse().ok())
            .ok_or("network")?;
        require(
            status.starts_with("100 ") && route["dev"] == device,
            "network",
        )?;
        for unit in [
            "AdGuardHome.service",
            "keepalived.service",
            "homelab-mesh-forward.service",
        ] {
            require(
                properties(unit, &["ActiveState"]).await?["ActiveState"] == "active",
                "network",
            )?;
        }
        let status = run("/usr/bin/upsc", &["apc@localhost", "ups.status"])
            .await
            .map_err(|_| "ups")?;
        let mut words = status.split_whitespace();
        require(
            words.clone().any(|s| s == "OL")
                && !words.any(|s| matches!(s, "OB" | "LB" | "FSD" | "OFF" | "ALARM")),
            "ups",
        )?;
        let ups = run("/usr/bin/upsc", &["-c", "apc@localhost"])
            .await
            .map_err(|_| "ups")?
            .lines()
            .map(str::parse::<IpAddr>)
            .collect::<std::result::Result<BTreeSet<_>, _>>()
            .map_err(|_| "ups")?;
        require(ups.iter().any(IpAddr::is_loopback), "ups")?;
        Ok(Health::Sentinel {
            device,
            gateway,
            source,
            ups,
        })
    }
}
async fn policy(unit: &str, allowed: &[&str]) -> Result<()> {
    let deps = ["RequiredBy", "BoundBy", "ConsistsOf", "PropagatesStopTo"];
    let p = properties(
        unit,
        &[
            "RefuseManualStart",
            "RefuseManualStop",
            deps[0],
            deps[1],
            deps[2],
            deps[3],
        ],
    )
    .await?;
    require(
        p["RefuseManualStart"] == "no"
            && p["RefuseManualStop"] == "no"
            && deps
                .iter()
                .all(|k| p[*k].split_whitespace().all(|u| allowed.contains(&u))),
        "unit-policy",
    )
}
async fn route(parts: &[&str]) -> Result<Value> {
    let mut args = vec!["-j", "-4", "route"];
    args.extend_from_slice(parts);
    let result: Vec<Value> = serde_json::from_str(&run("/usr/sbin/ip", &args).await?)?;
    let [single]: [Value; 1] = result.try_into().map_err(|_| "network")?;
    Ok(single)
}
async fn uplink() -> Result<(String, Ipv4Addr)> {
    let route = route(&["show", "default"]).await?;
    let dev = route["dev"]
        .as_str()
        .filter(|s| {
            (1..=15).contains(&s.len())
                && !s.starts_with('-')
                && s.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
        })
        .ok_or("network")?;
    Ok((
        dev.to_owned(),
        route["gateway"].as_str().ok_or("network")?.parse()?,
    ))
}
