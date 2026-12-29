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
//! started without it is started again once the Central API can be reached, and one
//! that stopped by itself while it held the registration is started without it.
//!
//! CrowdSec's state directory belongs to the account CrowdSec runs as. Whatever root
//! puts there is written beside its place and renamed over it, and what root reads
//! there is never a link, so a detector that was taken over cannot point root at
//! another file. Every call of CrowdSec's own tool that asks CrowdSec or reads its
//! state runs as CrowdSec's account, never as root. A call to CrowdSec's own local API
//! is given a sign-in whose address root checked, so nothing that account writes can
//! send such a call anywhere else. Asking the two programs for their version is the
//! one thing root does with them, as for every native application: it opens nothing
//! in CrowdSec's state directory and no connection. Only
//! the two actions an operator approves reach out: the registration with the Central
//! API and the enrolment at the Console.
#[cfg(target_os = "linux")]
use super::state;
use super::{
    Checked, Site,
    address::Shields,
    engine,
    lists::Lists,
    setup,
    state::{Central, State},
};
use crate::command;
use chrono::{DateTime, TimeDelta, Utc};
use serde_json::{Value, json};
use std::{fs, io::Read, path::Path, time::Duration};
use tokio::process::Command;

/// The Central API is tried again this long after it could not be reached.
const PROBE: TimeDelta = TimeDelta::minutes(2);

/// What a call of CrowdSec's tool holds on to until it ends: on Edge, the directory
/// with its configuration.
pub(super) type Scratch = Option<tempfile::TempDir>;

/// The check the Updates page runs after it started a new CrowdSec or installed a new
/// tool: the tool signs in to CrowdSec's own local API.
pub(super) async fn health(site: &Site) -> Checked<()> {
    if site.healthy(1).await {
        Ok(())
    } else {
        Err("security_detector_unhealthy")
    }
}

/// A small file as it is, or nothing when it is missing, large or, on Edge, a link or
/// anything else that is not a file: opening a pipe would wait for its other end.
fn small(path: &Path) -> Option<Vec<u8>> {
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    let file = options.open(path).ok()?;
    if !file.metadata().is_ok_and(|found| found.is_file()) {
        return None;
    }
    let mut data = Vec::new();
    file.take(64 * 1024 + 1).read_to_end(&mut data).ok()?;
    (data.len() <= 64 * 1024).then_some(data)
}

/// Whether a file of its own, not a link, holds something here.
fn filled(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|file| file.is_file() && file.len() > 0)
}

impl Site {
    /// Whether Edge holds a registration with the Central API. Only the size of the
    /// file is looked at, never what it holds.
    pub(super) fn registered(&self) -> bool {
        filled(&self.registration)
    }

    /// Whether this run of CrowdSec got the registration.
    pub(super) fn connected(&self) -> bool {
        filled(&self.central)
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

    /// CrowdSec's command line tool for one call, and what it needs while it runs.
    /// On Edge that is [`unit::bound`]: the tool runs as CrowdSec's account and is
    /// held to CrowdSec's own local API.
    pub(super) async fn tool(&self, arguments: &[&str]) -> Checked<(Command, Scratch)> {
        #[cfg(target_os = "linux")]
        return unit::bound(arguments).await;
        #[cfg(not(target_os = "linux"))]
        {
            const FAILED: &str = "security_detection_unavailable";
            let (program, fixed) = self.cscli.split_first().ok_or(FAILED)?;
            let arguments = fixed
                .iter()
                .map(String::as_str)
                .chain(arguments.iter().copied());
            let mut cscli =
                command::prepared(program, arguments, false, None).map_err(|_| FAILED)?;
            self.workstation(&mut cscli);
            Ok((cscli, None))
        }
    }

    /// Run CrowdSec's command line tool. Returns whether it succeeded, and its output.
    pub(super) async fn cscli(
        &self,
        arguments: &[&str],
        patience: Duration,
    ) -> Checked<(bool, String)> {
        const FAILED: &str = "security_detection_unavailable";
        let (cscli, _scratch) = self.tool(arguments).await?;
        let (status, text, _) = command::capture_command(cscli, None, patience)
            .await
            .map_err(|_| FAILED)?;
        Ok((status.success(), text))
    }

    /// Whether CrowdSec's tool can sign in to CrowdSec, tried for up to `seconds`.
    pub(super) async fn healthy(&self, seconds: u64) -> bool {
        let asked = async {
            loop {
                let answer = self.cscli(&["lapi", "status"], Duration::from_secs(10));
                if answer.await.is_ok_and(|(done, _)| done) {
                    return;
                }
                tokio::time::sleep(Duration::from_secs(2)).await;
            }
        };
        tokio::time::timeout(Duration::from_secs(seconds), asked)
            .await
            .is_ok()
    }

    /// Whether the Central API accepts a connection. Nothing is sent.
    async fn reachable(&self) -> bool {
        let connect = tokio::net::TcpStream::connect(self.api.as_str());
        tokio::time::timeout(Duration::from_secs(5), connect)
            .await
            .is_ok_and(|stream| stream.is_ok())
    }

    /// Have CrowdSec drop every decision a list brought. A CrowdSec that does not run
    /// keeps them until the next registration, which asks for this first.
    async fn unlist(&self) {
        if !setup::running().await {
            return;
        }
        for origin in ["CAPI", "lists"] {
            let _ = self
                .cscli(
                    &["decisions", "delete", "--origin", origin],
                    Duration::from_secs(60),
                )
                .await;
        }
    }
}

/// What CrowdSec learned about its connection when it last started, and a new start for
/// a CrowdSec that runs without its registration or stopped with it. The start is only
/// asked for here: the agent does not wait for it, so it keeps ending blocks on time.
pub(super) async fn refresh(site: &Site, state: &mut State, now: DateTime<Utc>) {
    if !site.registered() {
        state.central = Central::default();
        return;
    }
    let connected = site.connected();
    let asked = fs::symlink_metadata(&site.status)
        .and_then(|file| file.modified())
        .map(DateTime::<Utc>::from)
        .ok();
    let status = small(&site.status)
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
        if site.fallen().await {
            // CrowdSec stopped by itself while it held the registration. Its next start
            // goes without, so detection does not wait for whatever the cause is.
            central.tried_at = Some(now);
            central.restarts = central.restarts.saturating_add(1);
            site.start(false).await;
        } else if central.tried_at.is_none_or(|at| now - at > PROBE) {
            central.tried_at = None;
            central.restarts = 0;
        }
        return;
    }
    // CrowdSec started without its registration. It gets a new start when the Central
    // API accepts a connection again, and less and less often when that does not help:
    // then the Central API refuses the registration itself, or CrowdSec stops with it.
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
    if site.reachable().await && site.start(true).await {
        central.restarts = central.restarts.saturating_add(1);
    }
}

#[cfg(not(target_os = "linux"))]
impl Site {
    /// A workstation has no unit that stops or starts.
    async fn fallen(&self) -> bool {
        false
    }

    async fn start(&self, _: bool) -> bool {
        false
    }
}

#[cfg(not(target_os = "linux"))]
pub(super) async fn connect(_: &Site) -> Checked<bool> {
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
/// and the requests counted against them. The route is written again without them. A
/// disconnect does this first, so the terms never name a list Edge no longer receives.
pub(super) async fn forget(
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

/// Remove the registration from Edge and start CrowdSec without it. The machine
/// CrowdSec registered stays known to the Central API, and in a Console account, until
/// it is removed there or left unused. Returns whether Edge held a registration, and
/// whether CrowdSec was started again.
pub(super) async fn disconnect(site: &Site) -> (bool, Checked<bool>) {
    let registered = site.registered();
    #[cfg(target_os = "linux")]
    let restarted = unit::close(site).await;
    #[cfg(not(target_os = "linux"))]
    let restarted = Ok(false);
    // What CrowdSec still holds from the lists is ignored without a registration. It is
    // removed as well, so that a later registration starts from what it is sent.
    site.unlist().await;
    (registered, restarted)
}

/// Put the result of a connect on record.
pub(super) async fn connected(
    site: &Site,
    state: &mut State,
    fresh: bool,
    (actor, reason): (&str, &str),
    now: DateTime<Utc>,
) -> Checked<Value> {
    refresh(site, state, now).await;
    // The next run of the agent reads what the Central API sent.
    let mut lists = site.lists();
    (lists.read_at, lists.failed_at) = (None, None);
    site.keep(&lists)?;
    let reached = state.central.reached == Some(true);
    state.note(
        now,
        actor,
        if fresh { "central-connect" } else { "central-refresh" },
        "",
        reason,
        match (fresh, reached) {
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
        json!({"registered": true, "reached": reached, "enrolled": state.central.enrolled}),
    )
}

/// Put the result of a disconnect on record.
pub(super) fn disconnected(
    state: &mut State,
    (registered, restarted): (bool, Checked<bool>),
    (actor, reason): (&str, &str),
    now: DateTime<Utc>,
) -> Checked<Value> {
    state.note(
        now,
        actor,
        "central-disconnect",
        "",
        reason,
        match (registered, restarted.is_ok()) {
            (true, true) => {
                "The registration with CrowdSec's Central API was removed from Edge, with every listed address. CrowdSec reaches loopback only again."
            }
            (false, true) => "Edge held no registration. CrowdSec reaches loopback only.",
            (_, false) => {
                "Every listed address was removed from Edge. Removing the registration or starting CrowdSec without it did not finish; disconnecting again is safe."
            }
        },
    );
    Ok(json!({"registered": false, "restarted": restarted?}))
}

#[cfg(target_os = "linux")]
pub(super) use unit::{connect, enroll, open, opened, prepare};

#[cfg(target_os = "linux")]
mod unit {
    use super::*;
    use crate::edge_security::edge::{
        CONFIG, CSCLI, LIVE, LOCAL_API, PLAIN, SIGN_IN, STATUS, STORED,
    };
    use std::{
        io::ErrorKind,
        os::unix::fs::{MetadataExt, PermissionsExt, chown},
    };

    const UNIT: &str = "crowdsec.service";
    const SYSTEMD_RUN: &str = "/usr/bin/systemd-run";
    /// Opens CrowdSec's unit to the network. It exists only while Edge is registered,
    /// so a CrowdSec without a registration provably reaches loopback only.
    const OPENING: &str = "/etc/systemd/system/crowdsec.service.d/central.conf";
    const OPENED: &str = include_str!("central.conf");
    /// CrowdSec's Console options as the release ships them: nothing is shared.
    const CONSOLE: &[u8] = include_bytes!("../../files/edge/etc/crowdsec/console.yaml");
    /// CrowdSec's configuration as the release ships it.
    const SHIPPED: &str = include_str!("../../files/edge/etc/crowdsec/config.yaml");
    /// How the directory of one call of CrowdSec's tool is named, and the age from
    /// which one that was left behind is cleared away. No call runs that long.
    const SCRATCH: &str = "cscli-";
    const STALE: Duration = Duration::from_secs(600);

    /// The sign-in to CrowdSec's own local API that its unit writes for the tool.
    #[derive(serde::Deserialize)]
    struct SignIn {
        url: String,
        login: String,
        password: String,
    }

    /// The tool's sign-in, when it can be read. The file belongs to CrowdSec's account.
    fn sign_in() -> Option<SignIn> {
        serde_saphyr::from_slice(&small(Path::new(SIGN_IN))?).ok()
    }

    impl Site {
        /// Whether the tool's sign-in names another address than CrowdSec's own local
        /// API. Edge then asks nothing with it.
        pub(in crate::edge_security) fn elsewhere(&self) -> bool {
            sign_in().is_some_and(|found| found.url.trim_end_matches('/') != LOCAL_API)
        }
    }

    /// CrowdSec's tool for one call.
    ///
    /// The tool runs as CrowdSec's account, never as root, and reads only what root
    /// wrote for this call into a directory of its own: the configuration of this
    /// release, and a sign-in to CrowdSec's local API. The name and password in that
    /// sign-in come from the file CrowdSec's account writes. The address does not:
    /// it is the local API of this release, and when the file names another, nothing
    /// is run. So whatever that account puts into its files, a call reaches no other
    /// address, and root runs no program on them. The account cannot enter its own
    /// state directory from here, so the tool's working data lies in that directory
    /// too and goes with it.
    pub(super) async fn bound(arguments: &[&str]) -> Checked<(Command, Scratch)> {
        const FAILED: &str = "security_detection_unavailable";
        // The account systemd made up for the CrowdSec that runs. One that does not
        // run has none, and then there is nothing to ask either.
        let user: u32 = setup::shown(UNIT, "UID")
            .await
            .parse()
            .map_err(|_| FAILED)?;
        let group: u32 = setup::shown(UNIT, "GID")
            .await
            .parse()
            .map_err(|_| FAILED)?;
        let found = sign_in().ok_or(FAILED)?;
        // The setup's checklist says which of the two it is.
        if user == 0 || found.url.trim_end_matches('/') != LOCAL_API {
            return Err(FAILED);
        }
        // The one place under /run the agent's unit can write to. After a restart of
        // Edge it is not there until the agent has run.
        let run = Path::new(PLAIN).parent().ok_or(FAILED)?;
        if fs::create_dir(run).is_ok() {
            fs::set_permissions(run, fs::Permissions::from_mode(0o755))
                .map_err(|_| FAILED)?;
        }
        // A call that was stopped before it cleared its directory away leaves that to
        // a later one.
        for left in fs::read_dir(run).into_iter().flatten().flatten() {
            let stale = left
                .metadata()
                .and_then(|found| found.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age > STALE));
            if stale && left.file_name().to_string_lossy().starts_with(SCRATCH) {
                let _ = fs::remove_dir_all(left.path());
            }
        }
        // Root alone can enter the directory until everything in it is in place.
        let scratch = tempfile::Builder::new()
            .prefix(SCRATCH)
            .tempdir_in(run)
            .map_err(|_| FAILED)?;
        let at = scratch.path().to_str().ok_or(FAILED)?;
        let config = SHIPPED
            .replacen(
                "data_dir: /var/lib/crowdsec/data/",
                &format!("data_dir: {at}/data/"),
                1,
            )
            .replacen(
                &format!("credentials_path: {SIGN_IN}"),
                &format!("credentials_path: {at}/sign-in.yaml"),
                1,
            )
            .replacen(
                &format!("credentials_path: {LIVE}"),
                &format!("credentials_path: {at}/central.yaml"),
                1,
            );
        if config.matches(at).count() != 3 {
            return Err(FAILED);
        }
        // JSON is YAML, and it quotes whatever the name and the password hold.
        let granted =
            json!({"url": LOCAL_API, "login": found.login, "password": found.password});
        let readable = fs::Permissions::from_mode(0o640);
        let files = [
            ("config.yaml", config.into_bytes()),
            ("sign-in.yaml", granted.to_string().into_bytes()),
            // The tool reads no registration: a local call needs none, and the one
            // that registers makes a new one.
            ("central.yaml", Vec::new()),
        ];
        let placed = || -> std::io::Result<()> {
            for (name, data) in &files {
                let path = scratch.path().join(name);
                fs::write(&path, data)?;
                fs::set_permissions(&path, readable.clone())?;
                chown(&path, None, Some(group))?;
            }
            let data = scratch.path().join("data");
            fs::create_dir(&data)?;
            chown(&data, Some(user), Some(group))?;
            fs::set_permissions(&data, fs::Permissions::from_mode(0o700))?;
            chown(scratch.path(), None, Some(group))?;
            fs::set_permissions(scratch.path(), fs::Permissions::from_mode(0o750))
        };
        placed().map_err(|_| FAILED)?;
        let fixed = ["--config", &format!("{at}/config.yaml")];
        let arguments = fixed.into_iter().chain(arguments.iter().copied());
        let mut cscli =
            command::prepared(CSCLI, arguments, false, None).map_err(|_| FAILED)?;
        cscli.uid(user).gid(group).current_dir(scratch.path());
        Ok((cscli, Some(scratch)))
    }

    /// The account CrowdSec runs as, which owns its state directory.
    fn owner(site: &Site) -> Checked<(u32, u32)> {
        site.central
            .parent()
            .and_then(|directory| fs::metadata(directory).ok())
            .map(|directory| (directory.uid(), directory.gid()))
            .ok_or("security_write_failed")
    }

    /// Put a file into CrowdSec's state directory for the account that owns it. The
    /// data is written beside its place and renamed over it, which replaces a link
    /// under that name and never follows one.
    fn place(path: &Path, data: &[u8], owner: (u32, u32)) -> Checked<()> {
        use std::io::Write;
        const FAILED: &str = "security_write_failed";
        let mut staged = tempfile::Builder::new()
            .prefix(".homelab-security-")
            .suffix(".staged")
            .tempfile_in(path.parent().ok_or(FAILED)?)
            .map_err(|_| FAILED)?;
        std::os::unix::fs::fchown(staged.as_file(), Some(owner.0), Some(owner.1))
            .and_then(|()| staged.write_all(data))
            .and_then(|()| staged.as_file().sync_all())
            .map_err(|_| FAILED)?;
        staged.persist(path).map_err(|_| FAILED)?;
        Ok(())
    }

    /// What the unit of CrowdSec's tool is given: the account and the state directory
    /// of CrowdSec's unit, with the same limits and no privilege.
    const TOOL: [&str; 18] = [
        "DynamicUser=yes",
        "StateDirectory=crowdsec",
        "StateDirectoryMode=0750",
        "UMask=0027",
        "NoNewPrivileges=yes",
        "PrivateTmp=yes",
        "PrivateDevices=yes",
        "ProtectSystem=strict",
        "ProtectHome=yes",
        "ProtectKernelTunables=yes",
        "ProtectKernelModules=yes",
        "ProtectKernelLogs=yes",
        "ProtectControlGroups=yes",
        "RestrictSUIDSGID=yes",
        "LockPersonality=yes",
        "RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6",
        "CapabilityBoundingSet=",
        "AmbientCapabilities=",
    ];

    impl Site {
        /// Whether CrowdSec stopped by itself: systemd is about to start it again, or
        /// has given up.
        pub(super) async fn fallen(&self) -> bool {
            matches!(
                setup::shown(UNIT, "SubState").await.as_str(),
                "auto-restart" | "failed"
            )
        }

        /// Ask systemd for a new start of CrowdSec without waiting for it, with or
        /// without its registration. A start that is asked for here does not count
        /// against the unit's own limit on repeated starts. The registration only goes
        /// to a CrowdSec that runs: one an operator stopped stays stopped.
        pub(super) async fn start(&self, registered: bool) -> bool {
            let plain = Path::new(PLAIN);
            let marked = if registered {
                fs::remove_file(plain).is_ok() || !plain.exists()
            } else {
                // The agent's unit brings the directory. A change from the dashboard
                // can come before the agent's first run.
                plain.parent().is_some_and(|run| {
                    use std::os::unix::fs::PermissionsExt;
                    let made = fs::create_dir_all(run).is_ok();
                    // CrowdSec's account looks for the mark, so it can enter.
                    let _ = fs::set_permissions(run, fs::Permissions::from_mode(0o755));
                    made
                }) && state::replace(plain, b"", false).is_ok()
            };
            // Without the mark the start would be the same one again, so none is asked
            // for and systemd's own limit on repeated starts stays as it is.
            if !marked {
                return false;
            }
            let _ = setup::systemctl(&["reset-failed", UNIT], 10).await;
            let verb = if registered { "try-restart" } else { "restart" };
            setup::systemctl(&[verb, "--no-block", UNIT], 20).await
        }
    }

    /// Start CrowdSec again with its registration and wait until the tool can sign in.
    async fn restarted(site: &Site) -> Checked<()> {
        let _ = fs::remove_file(PLAIN);
        let _ = setup::systemctl(&["reset-failed", UNIT], 10).await;
        if setup::systemctl(&["restart", UNIT], 120).await && site.healthy(60).await {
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
            return Ok(());
        }
        if wanted {
            // An opening systemd did not read is not left for its next reading.
            let _ = fs::remove_file(path);
            let _ = setup::systemctl(&["daemon-reload"], 60).await;
        }
        Err(FAILED)
    }

    /// Have CrowdSec's tool register a machine with the Central API. The tool makes up
    /// a name and a password and writes them into the directory of this call, which
    /// its account and root can enter and nobody else. From there root takes them to
    /// CrowdSec's own directory, as a file and never through a link. Neither is put
    /// into a message, printed or logged here.
    async fn register(site: &Site) -> Checked<()> {
        const FAILED: &str = "security_central_unreachable";
        let owner = owner(site)?;
        let (cscli, scratch) =
            bound(&["capi", "register", "--file", "data/registration.yaml"])
                .await
                .map_err(|_| FAILED)?;
        let made = scratch
            .as_ref()
            .ok_or(FAILED)?
            .path()
            .join("data/registration.yaml");
        let done = command::capture_command(cscli, None, Duration::from_secs(60))
            .await
            .is_ok_and(|(status, ..)| status.success());
        let data = small(&made).filter(|data| done && !data.is_empty());
        let data = data.ok_or(FAILED)?;
        place(&site.registration, &data, owner)
            .and_then(|()| place(&site.central, &data, owner))
            .map_err(|_| FAILED)
    }

    /// Register CrowdSec with the Central API, or, with a registration, start CrowdSec
    /// again so that it signs in anew and learns what the Console says about it.
    /// Returns whether the registration is a new one.
    pub(in crate::edge_security) async fn connect(site: &Site) -> Checked<bool> {
        if !site.healthy(5).await {
            return Err("security_setup_incomplete");
        }
        let fresh = !site.registered();
        open(true).await?;
        if fresh {
            let made = async {
                // Without a registration this run of CrowdSec holds none. Whatever is
                // under that name instead goes before CrowdSec's tool reads it.
                place(&site.central, b"", owner(site)?)?;
                // Whatever an earlier registration left in CrowdSec goes too, so the
                // lists start from what this one is sent.
                site.unlist().await;
                register(site).await
            };
            // Whatever stopped it, a registration that was not made leaves nothing:
            // no file, and no opening of the unit to the network.
            if let Err(code) = made.await {
                let _ = fs::remove_file(&site.registration);
                let _ = owner(site).and_then(|owner| place(&site.central, b"", owner));
                open(false).await?;
                return Err(code);
            }
        }
        restarted(site).await.map(|()| fresh)
    }

    /// Take the registration and the opening away and start CrowdSec without them.
    /// Returns whether CrowdSec was running and was started again.
    pub(super) async fn close(site: &Site) -> Checked<bool> {
        const FAILED: &str = "security_write_failed";
        // Each step is taken whatever became of the one before it, so that a step
        // that fails does not leave the unit open to the network.
        let removed = match fs::remove_file(&site.registration) {
            Err(error) if error.kind() != ErrorKind::NotFound => Err(FAILED),
            _ => Ok(()),
        };
        let closed = open(false).await;
        // The step before CrowdSec's next start empties this file as well.
        if fs::symlink_metadata(&site.central).is_ok() {
            let _ = owner(site).and_then(|owner| place(&site.central, b"", owner));
        }
        let _ = fs::remove_file(PLAIN);
        removed?;
        closed?;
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
        // The tool waits for the Console, which can take a while. The agent and the
        // guard keep running meanwhile; only another change to the connection waits.
        let _works = site.hold("works", Duration::from_secs(20))?;
        // The account of CrowdSec's unit, as systemd names it. A unit that names the
        // same account shares it, so the tool runs as the account CrowdSec runs as.
        let account = setup::shown(UNIT, "User").await;
        if account.is_empty() {
            eprintln!("CrowdSec's unit names no account to run its tool as.");
            return Err(FAILED);
        }
        // The tool writes its Console options whatever they were. It gets a copy to
        // write in the place of the file CrowdSec reads, which stays as the release
        // ships it: nothing is shared. Which number the tool's account has is not known
        // before its unit starts, so the copy is writable for any account, and lies in
        // a directory only root can enter: no other account reaches it by a path.
        let scratch = tempfile::Builder::new()
            .prefix(".homelab-security-")
            .tempdir_in(&site.data)
            .map_err(|_| FAILED)?;
        let options = scratch.path().join("console.yaml");
        fs::write(&options, CONSOLE)
            .and_then(|()| {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&options, fs::Permissions::from_mode(0o666))
            })
            .map_err(|_| FAILED)?;
        let (Some(options), Some(console)) = (options.to_str(), site.console.to_str())
        else {
            return Err(FAILED);
        };
        // CrowdSec's tool runs in a unit of its own as CrowdSec's account, with what
        // that account can reach and nothing more. A link a taken-over detector put
        // into its state directory then leads the tool nowhere the detector could not
        // go itself.
        let enrolled = tokio::process::Command::new(SYSTEMD_RUN)
            .args(["--quiet", "--wait", "--collect", "--pipe"])
            .args(TOOL.map(|property| format!("--property={property}")))
            .arg(format!("--property=User={account}"))
            .arg(format!("--property=BindPaths={options}:{console}"))
            .args([
                CSCLI,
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
        if !enrolled {
            eprintln!("CrowdSec's tool could not ask the Console for a link.");
            return Err(FAILED);
        }
        let _lock = site.lock(Duration::from_secs(20))?;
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
    /// the Central API accepts it, and keep what the Console said for the dashboard. A
    /// start the agent asked for after CrowdSec stopped with its registration goes
    /// without it.
    pub(in crate::edge_security) async fn prepare() -> Checked<()> {
        let live = Path::new(LIVE);
        let stored = fs::read(STORED).unwrap_or_default();
        if stored.is_empty() {
            let _ = fs::remove_file(STATUS);
            return state::replace(live, b"", true);
        }
        if Path::new(PLAIN).exists() {
            let held = json!({"authenticated": false, "enrolled": false, "plan": ""});
            state::replace(Path::new(STATUS), held.to_string().as_bytes(), true)?;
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
