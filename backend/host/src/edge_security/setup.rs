//! What the feature needs on Edge before it can do anything, and the one action that
//! brings a host there. The release ships every file through Edge's host files; what is
//! left is to install the two CrowdSec programs, have systemd read the units and start
//! them. The action does only what is missing, so it is safe to run again on a host
//! that is half set up, and after an interruption.
use super::{Checked, Site};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};

/// One thing the feature needs. `action` says who can provide it: `setup` is this
/// module's action, `host-files` is the approval of Edge's host files, `updates` is the
/// Updates page, and `wait` is nobody.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
fn step(key: &str, label: &str, missing: Option<(&str, String)>) -> Value {
    let (action, detail) = missing.unzip();
    json!({
        "key": key,
        "label": label,
        "done": action.is_none(),
        "action": action,
        "detail": detail,
    })
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn steps(_: &Site, _: DateTime<Utc>) -> Vec<Value> {
    Vec::new()
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn run(_: &Site, _: Option<&str>) -> (Checked<Value>, Option<String>) {
    (Err("security_edge_only"), None)
}

/// A workstation has no unit that could be stopped.
#[cfg(not(target_os = "linux"))]
pub(super) async fn running() -> bool {
    true
}

#[cfg(target_os = "linux")]
pub(super) use host::{healthy, run, running, shown, steps, systemctl};

#[cfg(target_os = "linux")]
mod host {
    use super::*;
    use crate::{
        command,
        edge_security::{AGENT_QUIET, central},
        native,
    };
    use std::{path::Path, time::Duration};

    const SYSTEMCTL: &str = "/usr/bin/systemctl";
    const DETECTOR: &str = "crowdsec.service";
    const TIMERS: [&str; 2] = [
        "homelab-security-guard.timer",
        "homelab-security-sync.timer",
    ];
    const TRAEFIK: &str = "traefik-edge.service";
    /// The files of the release that the units and CrowdSec cannot start without.
    const FILES: [&str; 6] = [
        "/etc/crowdsec/config.yaml",
        "/etc/crowdsec/console.yaml",
        "/etc/systemd/system/crowdsec.service",
        "/etc/systemd/system/homelab-security-guard.timer",
        "/etc/systemd/system/homelab-security-sync.timer",
        "/etc/systemd/system/traefik-edge.service.d/security.conf",
    ];

    pub(in crate::edge_security) async fn systemctl(
        arguments: &[&str],
        seconds: u64,
    ) -> bool {
        command::capture_with_timeout(
            SYSTEMCTL,
            arguments,
            false,
            Duration::from_secs(seconds),
        )
        .await
        .is_ok_and(|(status, _)| status.success())
    }

    /// One property of one unit, as systemd has it loaded.
    pub(in crate::edge_security) async fn shown(unit: &str, property: &str) -> String {
        let property = format!("--property={property}");
        command::capture_with_timeout(
            SYSTEMCTL,
            ["show", &property, "--value", unit],
            false,
            Duration::from_secs(10),
        )
        .await
        .map(|(_, text)| text.trim().to_owned())
        .unwrap_or_default()
    }

    async fn started(unit: &str) -> bool {
        shown(unit, "ActiveState").await == "active"
    }

    pub(in crate::edge_security) async fn running() -> bool {
        started(DETECTOR).await
    }

    /// Whether CrowdSec's tool can sign in to CrowdSec, tried for up to `seconds`.
    pub(in crate::edge_security) async fn healthy(seconds: u64) -> bool {
        let Ok(check) = native::crowdsec_health() else {
            return false;
        };
        let Some((program, arguments)) = check.split_first() else {
            return false;
        };
        let asked = async {
            loop {
                let answer = command::capture_with_timeout(
                    program,
                    arguments,
                    false,
                    Duration::from_secs(10),
                )
                .await;
                if answer.is_ok_and(|(status, _)| status.success()) {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(seconds), asked)
            .await
            .is_ok()
    }

    fn absent() -> Vec<&'static str> {
        FILES
            .into_iter()
            .filter(|file| !Path::new(file).is_file())
            .collect()
    }

    pub(in crate::edge_security) async fn steps(
        site: &Site,
        now: DateTime<Utc>,
    ) -> Vec<Value> {
        let absent = absent();
        let files = (!absent.is_empty()).then(|| {
            (
                "host-files",
                format!(
                    "Edge's host files are not applied yet. Missing: {}.",
                    absent.join(", ")
                ),
            )
        });
        let programs = match native::crowdsec().await {
            _ if native::crowdsec_pending() => Some((
                "setup",
                "An update of CrowdSec was cut short before its check. The setup returns both programs to the version they had."
                    .to_owned(),
            )),
            Ok([Some(service), Some(tool)]) if service == tool => None,
            Ok([Some(service), Some(tool)]) => Some((
                "updates",
                format!(
                    "CrowdSec is {service} and cscli is {tool}. Updating either on the Updates page brings both to one version."
                ),
            )),
            Ok(_) => Some((
                "setup",
                "CrowdSec and its command line tool are not both installed.".to_owned(),
            )),
            Err(_) => Some((
                "wait",
                "The installed CrowdSec programs do not report a version.".to_owned(),
            )),
        };
        let mut unread = Vec::new();
        for unit in [DETECTOR, TIMERS[0], TIMERS[1], TRAEFIK] {
            if shown(unit, "NeedDaemonReload").await == "yes" {
                unread.push(unit);
            }
        }
        let guarded = shown(TRAEFIK, "ExecStartPre")
            .await
            .contains("homelab-security-block.yml");
        let units = if !unread.is_empty() {
            Some((
                "setup",
                format!(
                    "systemd has not read the files of this release for {}.",
                    unread.join(", ")
                ),
            ))
        } else if !guarded {
            Some((
                "setup",
                "Traefik's unit does not remove a leftover block route at its start yet."
                    .to_owned(),
            ))
        } else {
            None
        };
        let mut idle = Vec::new();
        for unit in [DETECTOR, TIMERS[0], TIMERS[1]] {
            if shown(unit, "UnitFileState").await != "enabled" || !started(unit).await {
                idle.push(unit);
            }
        }
        let services = (!idle.is_empty()).then(|| {
            (
                "setup",
                format!("Not enabled or not running: {}.", idle.join(", ")),
            )
        });
        let answering = if idle.contains(&DETECTOR) {
            Some(("setup", "CrowdSec does not run yet.".to_owned()))
        } else if healthy(1).await {
            None
        } else {
            Some((
                "wait",
                "CrowdSec runs, but its command line tool cannot sign in to it."
                    .to_owned(),
            ))
        };
        let quiet = ["agent", "guard"]
            .into_iter()
            .filter(|name| {
                site.beaten(name)
                    .is_none_or(|at| now - at > AGENT_QUIET * 2)
            })
            .collect::<Vec<_>>();
        let agents = if quiet.is_empty() {
            None
        } else if TIMERS.iter().any(|timer| idle.contains(timer)) {
            Some((
                "setup",
                "The timers that start the agent and the guard do not run yet."
                    .to_owned(),
            ))
        } else {
            Some((
                "wait",
                format!(
                    "No recent run of the {}. Its timer starts it within a minute.",
                    quiet.join(" and the ")
                ),
            ))
        };
        let signins = (!site.signins()).then(|| {
            (
                "host-files",
                "The route that logs Auth's answer to each sign-in is not installed, so refused sign-ins are not detected."
                    .to_owned(),
            )
        });
        let opening = (site.registered() != central::opened()).then(|| {
            (
                "setup",
                if site.registered() {
                    "CrowdSec is registered with its Central API, but its unit is not open to the network as this release ships it."
                } else {
                    "CrowdSec's unit is open to the network without a registration."
                }
                .to_owned(),
            )
        });
        vec![
            step("files", "Edge's host files are applied", files),
            step(
                "programs",
                "CrowdSec and cscli are installed as one version",
                programs,
            ),
            step("units", "systemd has read this release's units", units),
            step(
                "services",
                "Detection, the agent's timer and the guard's timer run",
                services,
            ),
            step(
                "detector",
                "CrowdSec answers its command line tool",
                answering,
            ),
            step("agents", "The agent and the guard ran recently", agents),
            step("signins", "Auth's answers to sign-ins are logged", signins),
            step(
                "network",
                "CrowdSec's reach matches its registration",
                opening,
            ),
        ]
    }

    /// The two programs, installed where one or both are missing. Both come from
    /// one release: a host that has one of them gets the other at that version, and a
    /// host that has neither gets the version asked for.
    async fn programs(version: Option<&str>) -> Checked<Vec<String>> {
        let found = native::crowdsec()
            .await
            .map_err(|_| "security_setup_failed")?;
        let wanted = match &found {
            [Some(_), Some(_)] => None,
            [Some(version), None] | [None, Some(version)] => Some(version.as_str()),
            [None, None] => Some(version.ok_or("security_setup_version_missing")?),
        };
        let mut installed = Vec::new();
        if let Some(version) = wanted {
            for (name, present) in ["crowdsec", "cscli"].into_iter().zip(&found) {
                if present.is_none() {
                    native::first_install(name, version)
                        .await
                        .map_err(|_| "security_install_failed")?;
                    installed.push(format!("{name} {version}"));
                }
            }
        }
        Ok(installed)
    }

    /// Install what is missing and start what is not running. Nothing here turns
    /// blocking on: a host that was just set up is in Observe. Returns the outcome,
    /// and what the history says about it when something was done.
    pub(in crate::edge_security) async fn run(
        site: &Site,
        version: Option<&str>,
    ) -> (Checked<Value>, Option<String>) {
        if !absent().is_empty() {
            return (Err("security_host_files_missing"), None);
        }
        // An update of the two programs that was cut short goes back first.
        let returned = native::crowdsec_unfinished().await;
        let installed = match programs(version).await {
            Ok(installed) => installed,
            Err(code) => return (Err(code), None),
        };
        if let Err(code) = central::open(site.registered()).await {
            return (Err(code), None);
        }
        // A start an operator asks for does not count against the unit's own limit on
        // repeated starts.
        let _ = systemctl(&["reset-failed", DETECTOR], 10).await;
        let started = systemctl(&["daemon-reload"], 60).await
            && systemctl(&["enable", "--now", DETECTOR, TIMERS[0], TIMERS[1]], 120).await
            && healthy(60).await;
        let steps = steps(site, Utc::now()).await;
        let complete = steps.iter().all(|step| step["done"] == true);
        let note = format!(
            "{}{} {}",
            if returned {
                "An update that was cut short was taken back. "
            } else {
                ""
            },
            if installed.is_empty() {
                "Nothing had to be installed.".to_owned()
            } else {
                format!("Installed {}.", installed.join(" and "))
            },
            match (started, complete) {
                (true, true) => "Detection runs.",
                (true, false) => "Detection was started. Some steps are still open.",
                (false, _) => "Detection could not be started.",
            }
        );
        let outcome = if started {
            Ok(json!({"installed": installed, "complete": complete, "steps": steps}))
        } else {
            Err("security_setup_failed")
        };
        (outcome, Some(note))
    }
}
