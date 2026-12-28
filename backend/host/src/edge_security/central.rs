//! The optional connection to CrowdSec's Central API and Console.
//!
//! Without it CrowdSec runs with an empty credentials file, and its unit can reach
//! loopback only. Connecting registers CrowdSec as a machine with the Central API, which
//! then sends it the free community list, and opens its unit to the network. Sharing
//! stays off: CrowdSec sends no event, address or log of Edge.
//!
//! CrowdSec stops at its start when it holds credentials and cannot sign in. Detection
//! must not depend on the internet, so the registration is kept in a file of its own, and
//! every start of CrowdSec gets it only when the Central API answers. A CrowdSec that
//! started without it is started again once the Central API can be reached.
#[cfg(target_os = "linux")]
use super::setup;
#[cfg(target_os = "linux")]
use super::state;
use super::{
    Checked, Site,
    address::Shields,
    engine,
    lists::Lists,
    state::{Central, State},
};
use crate::command;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};
use std::{fs, time::Duration};

/// The Central API is tried again this long after it could not be reached.
const PROBE: TimeDelta = TimeDelta::minutes(2);

impl Site {
    /// Whether Edge holds a registration with the Central API. Only the size of the
    /// file is looked at, never what it holds.
    pub(super) fn registered(&self) -> bool {
        fs::metadata(&self.registration)
            .is_ok_and(|file| file.is_file() && file.len() > 0)
    }

    /// Whether this run of CrowdSec got the registration.
    pub(super) fn connected(&self) -> bool {
        fs::metadata(&self.central).is_ok_and(|file| file.is_file() && file.len() > 0)
    }

    /// Whether CrowdSec's Console options that share something are all off, or nothing
    /// when the file cannot be read.
    pub(super) fn unshared(&self) -> Option<bool> {
        let text = fs::read_to_string(&self.console).ok()?;
        let options: std::collections::BTreeMap<String, serde_json::Value> =
            serde_saphyr::from_str(&text).ok()?;
        Some(
            !options
                .iter()
                .any(|(name, on)| name.starts_with("share_") && on != &json!(false)),
        )
    }

    /// Run CrowdSec's command line tool. Returns whether it succeeded, and its output.
    pub(super) async fn cscli(
        &self,
        arguments: &[&str],
        patience: Duration,
    ) -> Checked<(bool, String)> {
        const FAILED: &str = "security_detection_unavailable";
        let (program, fixed) = self.cscli.split_first().ok_or(FAILED)?;
        let arguments = fixed
            .iter()
            .map(String::as_str)
            .chain(arguments.iter().copied());
        #[cfg_attr(target_os = "linux", expect(unused_mut))]
        let mut cscli =
            command::prepared(program, arguments, false, None).map_err(|_| FAILED)?;
        #[cfg(not(target_os = "linux"))]
        self.workstation(&mut cscli);
        let (status, text, _) = command::capture_command(cscli, None, patience)
            .await
            .map_err(|_| FAILED)?;
        Ok((status.success(), text))
    }

    /// Whether the Central API accepts a connection. Nothing is sent.
    async fn reachable(&self) -> bool {
        let connect = tokio::net::TcpStream::connect(self.api.as_str());
        tokio::time::timeout(Duration::from_secs(5), connect)
            .await
            .is_ok_and(|stream| stream.is_ok())
    }
}

/// What CrowdSec learned about its connection when it last started, and a new start for
/// a CrowdSec that runs without its registration.
pub(super) async fn refresh(site: &Site, state: &mut State, now: DateTime<Utc>) {
    if !site.registered() {
        state.central = Central::default();
        return;
    }
    let connected = site.connected();
    let asked = fs::metadata(&site.status)
        .and_then(|file| file.modified())
        .map(DateTime::<Utc>::from)
        .ok();
    let status = fs::read(&site.status)
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .unwrap_or_default();
    let central = &mut state.central;
    central.connected = connected;
    central.checked_at = asked;
    central.reached = asked.map(|_| connected && status["authenticated"] == true);
    if central.reached == Some(true) {
        central.reached_at = asked;
    }
    central.enrolled = connected && status["enrolled"] == true;
    central.plan = status["plan"]
        .as_str()
        .filter(|plan| connected && plan.len() <= 40 && !plan.contains(char::is_control))
        .unwrap_or_default()
        .to_owned();
    if connected {
        central.tried_at = None;
        central.restarts = 0;
        return;
    }
    // CrowdSec started without its registration. It gets a new start when the Central
    // API accepts a connection again, and less and less often when that does not help:
    // then the Central API refuses the registration itself.
    let wait = if central.restarts == 0 {
        PROBE
    } else {
        TimeDelta::minutes(i64::from(5_u16 << central.restarts.min(4)).min(60))
    };
    if central
        .tried_at
        .is_some_and(|at| at <= now && now - at < wait)
    {
        return;
    }
    central.tried_at = Some(now);
    if site.reachable().await && site.restart().await {
        central.restarts = central.restarts.saturating_add(1);
    }
}

#[cfg(not(target_os = "linux"))]
impl Site {
    /// A workstation has no unit to start again.
    async fn restart(&self) -> bool {
        false
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn connect(
    _: &Site,
    _: &mut State,
    _: &str,
    _: &str,
    _: DateTime<Utc>,
) -> Checked<Value> {
    Err("security_edge_only")
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn enroll(_: &Site) -> Checked<()> {
    Err("security_edge_only")
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn prepare() -> Checked<()> {
    Err("security_edge_only")
}

/// Forget what the lists brought: their addresses, their place in the confirmed terms
/// and the requests counted against them. The route is written again without them.
async fn forget(
    site: &Site,
    state: &mut State,
    shields: Option<&Shields>,
    actor: &str,
    now: DateTime<Utc>,
) -> Checked<()> {
    site.keep(&Lists::default())?;
    state.central = Central::default();
    state.hits.clear();
    if let Some(policy) = &mut state.policy {
        policy.lists.clear();
    }
    let listed = state
        .enforcement
        .as_mut()
        .is_some_and(|terms| !std::mem::take(&mut terms.lists).is_empty());
    if listed
        && !engine::publish(site, state, &Lists::default(), shields, now, None).await
    {
        engine::release(
            site,
            state,
            now,
            actor,
            "Traefik did not confirm the route without the lists.",
        )?;
    }
    Ok(())
}

/// Remove the registration from Edge, and everything it brought. The machine CrowdSec
/// registered stays known to the Central API, and in a Console account, until it is
/// removed there or left unused.
pub(super) async fn disconnect(
    site: &Site,
    state: &mut State,
    shields: Option<&Shields>,
    actor: &str,
    reason: &str,
    now: DateTime<Utc>,
) -> Checked<Value> {
    let registered = site.registered();
    #[cfg(target_os = "linux")]
    let restarted = unit::close(site).await?;
    #[cfg(not(target_os = "linux"))]
    let restarted = false;
    // What CrowdSec still holds from the lists is ignored without a registration. It is
    // removed as well, so that a later registration starts from what it is sent.
    for origin in ["CAPI", "lists"] {
        let _ = site
            .cscli(
                &["decisions", "delete", "--origin", origin],
                Duration::from_secs(60),
            )
            .await;
    }
    forget(site, state, shields, actor, now).await?;
    state.note(
        now,
        actor,
        "central-disconnect",
        "",
        reason,
        if registered {
            "The registration with CrowdSec's Central API was removed from Edge, with every listed address. CrowdSec reaches loopback only again."
        } else {
            "Edge held no registration. CrowdSec reaches loopback only."
        },
    );
    Ok(json!({"registered": false, "restarted": restarted}))
}

#[cfg(target_os = "linux")]
pub(super) use unit::{connect, enroll, open, opened, prepare};

#[cfg(target_os = "linux")]
mod unit {
    use super::*;
    use crate::edge_security::edge::{CONFIG, CSCLI, LIVE, STATUS, STORED};
    use std::{
        io::ErrorKind,
        os::unix::fs::{MetadataExt, PermissionsExt},
        path::Path,
    };

    const UNIT: &str = "crowdsec.service";
    /// Opens CrowdSec's unit to the network. It exists only while Edge is registered,
    /// so a CrowdSec without a registration provably reaches loopback only.
    const OPENING: &str = "/etc/systemd/system/crowdsec.service.d/central.conf";
    const OPENED: &str = include_str!("central.conf");
    /// CrowdSec's Console options as the release ships them: nothing is shared.
    const CONSOLE: &[u8] = include_bytes!("../../files/edge/etc/crowdsec/console.yaml");

    /// Give a file root made in CrowdSec's state directory to the account CrowdSec
    /// runs as, which owns that directory.
    fn hand_over(path: &Path) -> Checked<()> {
        const FAILED: &str = "security_write_failed";
        let owner = path
            .parent()
            .and_then(|directory| fs::metadata(directory).ok())
            .ok_or(FAILED)?;
        std::os::unix::fs::chown(path, Some(owner.uid()), Some(owner.gid()))
            .and_then(|()| fs::set_permissions(path, fs::Permissions::from_mode(0o600)))
            .map_err(|_| FAILED)
    }

    /// The same for everything root made below that directory.
    fn hand_back(directory: &Path, owner: (u32, u32)) {
        for entry in fs::read_dir(directory).into_iter().flatten().flatten() {
            let Ok(found) = entry.metadata() else {
                continue;
            };
            if found.uid() == 0 && !found.file_type().is_symlink() {
                let _ =
                    std::os::unix::fs::chown(entry.path(), Some(owner.0), Some(owner.1));
            }
            if found.is_dir() {
                hand_back(&entry.path(), owner);
            }
        }
    }

    impl Site {
        pub(super) async fn restart(&self) -> bool {
            setup::systemctl(&["restart", UNIT], 120).await
        }
    }

    /// Start CrowdSec again and wait until the tool can sign in to it.
    async fn restarted(site: &Site) -> Checked<()> {
        if site.restart().await && setup::healthy(60).await {
            Ok(())
        } else {
            Err("security_detector_unhealthy")
        }
    }

    /// Whether the unit's opening to the network is in place as this release ships it.
    pub(in crate::edge_security) fn opened() -> bool {
        fs::read(OPENING).is_ok_and(|found| found == OPENED.as_bytes())
    }

    /// Put the opening in place, or take it away, and have systemd read the change.
    pub(in crate::edge_security) async fn open(wanted: bool) -> Checked<()> {
        const FAILED: &str = "security_write_failed";
        let path = Path::new(OPENING);
        if wanted == opened() && (wanted || !path.exists()) {
            return Ok(());
        }
        if wanted {
            fs::create_dir_all(path.parent().ok_or(FAILED)?).map_err(|_| FAILED)?;
            state::replace(path, OPENED.as_bytes(), false)?;
        } else {
            match fs::remove_file(path) {
                Err(error) if error.kind() != ErrorKind::NotFound => return Err(FAILED),
                _ => {}
            }
        }
        if setup::systemctl(&["daemon-reload"], 60).await {
            Ok(())
        } else {
            Err(FAILED)
        }
    }

    /// Register CrowdSec with the Central API, or, with a registration, start CrowdSec
    /// again so that it signs in anew and learns what the Console says about it.
    pub(in crate::edge_security) async fn connect(
        site: &Site,
        state: &mut State,
        actor: &str,
        reason: &str,
        now: DateTime<Utc>,
    ) -> Checked<Value> {
        if !setup::healthy(5).await {
            return Err("security_setup_incomplete");
        }
        let fresh = !site.registered();
        open(true).await?;
        if fresh {
            // The tool registers a machine name and a password it makes up, and writes
            // them to the file CrowdSec reads. Neither is read, printed or logged here.
            let registered = site
                .cscli(&["capi", "register"], Duration::from_secs(60))
                .await
                .is_ok_and(|(done, _)| done)
                && site.connected()
                && fs::copy(&site.central, &site.registration).is_ok()
                && hand_over(&site.registration).is_ok()
                && hand_over(&site.central).is_ok();
            if !registered {
                let _ = fs::remove_file(&site.registration);
                let _ = fs::write(&site.central, b"");
                open(false).await?;
                return Err("security_central_unreachable");
            }
        }
        restarted(site).await?;
        super::refresh(site, state, now).await;
        // The next run of the agent reads what the Central API sent.
        let mut lists = site.lists();
        (lists.read_at, lists.failed_at) = (None, None);
        site.keep(&lists)?;
        let connected = state.central.reached == Some(true);
        state.note(
            now,
            actor,
            if fresh { "central-connect" } else { "central-refresh" },
            "",
            reason,
            match (fresh, connected) {
                (true, true) => {
                    "CrowdSec is registered with its Central API and signed in. It receives the community list and shares no event, address or log."
                }
                (false, true) => "CrowdSec started again and signed in to its Central API.",
                (_, false) => {
                    "CrowdSec holds a registration but could not sign in to its Central API, so it runs without it and tries again."
                }
            },
        );
        Ok(
            json!({"registered": true, "reached": connected, "enrolled": state.central.enrolled}),
        )
    }

    /// Take the registration and the opening away and start CrowdSec without them.
    pub(super) async fn close(site: &Site) -> Checked<bool> {
        const FAILED: &str = "security_write_failed";
        match fs::remove_file(&site.registration) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(FAILED),
            _ => {}
        }
        // Emptied in place: the file stays the one CrowdSec's own account owns.
        if site.central.exists() {
            fs::write(&site.central, b"").map_err(|_| FAILED)?;
        }
        open(false).await?;
        if !setup::running().await {
            return Ok(false);
        }
        restarted(site).await.map(|()| true)
    }

    /// `homelab-host edge-security enroll`, at Edge's console: ask the Console for a
    /// link that adds this CrowdSec to the account of whoever opens it. No key is
    /// typed, and the link goes from CrowdSec's tool to the terminal and nowhere else.
    pub(in crate::edge_security) async fn enroll(site: &Site) -> Checked<()> {
        const FAILED: &str = "security_central_failed";
        if !site.connected() {
            eprintln!(
                "CrowdSec is not connected to its Central API. Connect it on the dashboard's Security page first."
            );
            return Err("security_central_not_connected");
        }
        let _lock = site.lock(Duration::from_secs(20))?;
        let owner = fs::metadata(site.central.parent().ok_or(FAILED)?)
            .map(|directory| (directory.uid(), directory.gid()))
            .map_err(|_| FAILED)?;
        let enrolled = tokio::process::Command::new(CSCLI)
            .args([
                "--config",
                CONFIG,
                "console",
                "enroll",
                "--quick",
                "--name",
                "edge",
                "--disable",
                "all",
            ])
            .env_clear()
            .env("PATH", "/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin")
            .status()
            .await
            .is_ok_and(|status| status.success());
        // The tool writes its Console options again whatever they were, and it works
        // on CrowdSec's database as root. Both are put back as they were.
        state::replace(&site.console, CONSOLE, false)?;
        if let Some(directory) = site.central.parent() {
            hand_back(directory, owner);
        }
        if !enrolled {
            eprintln!("CrowdSec's tool could not ask the Console for a link.");
            return Err(FAILED);
        }
        let mut state = site.load()?;
        state.note(
            Utc::now(),
            engine::CONSOLE,
            "enroll",
            "",
            "",
            "A link that adds Edge to a CrowdSec Console account was asked for at Edge's console. Every sharing option stays off.",
        );
        site.save(&state)?;
        println!(
            "\nOpen the link above in a browser that is signed in to the CrowdSec Console and accept Edge there.\nThen choose \"Refresh connection\" on the dashboard's Security page."
        );
        Ok(())
    }

    /// `homelab-host edge-security detector`, as a step before every start of CrowdSec
    /// and as the account CrowdSec runs as: give this run the registration only when
    /// the Central API accepts it, and keep what the Console said for the dashboard.
    pub(in crate::edge_security) async fn prepare() -> Checked<()> {
        let live = Path::new(LIVE);
        let stored = fs::read(STORED).unwrap_or_default();
        if stored.is_empty() {
            let _ = fs::remove_file(STATUS);
            return state::replace(live, b"", true);
        }
        state::replace(live, &stored, true)?;
        let answer = command::capture_with_timeout(
            CSCLI,
            ["--config", CONFIG, "console", "status", "--output", "json"],
            false,
            Duration::from_secs(30),
        )
        .await
        .ok()
        .filter(|(status, _)| status.success())
        .and_then(|(_, text)| serde_json::from_str::<Value>(&text).ok())
        .unwrap_or_default();
        let console = &answer["console"];
        let reached = console["authenticated"] == true;
        let kept = json!({
            "authenticated": reached,
            "enrolled": console["enrolled"] == true,
            "plan": console["plan"].as_str().unwrap_or_default(),
        });
        state::replace(Path::new(STATUS), kept.to_string().as_bytes(), true)?;
        if !reached {
            state::replace(live, b"", true)?;
        }
        Ok(())
    }
}
