//! The hypervisor takes instructions only for a recipe registered on that host.
mod bus;
pub(crate) mod check;
mod ha;
mod idle;
pub(crate) use idle::idle_exporter;
pub mod journal;
mod physical;
mod receiver;
#[cfg(unix)]
pub(crate) use receiver::UNIFI_LISTENER;
pub mod report;
use crate::{Result, command, files};
use homelab_versions::targets::{network_unit, valid_invocation as invocation};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::Path,
    time::Duration,
};
use uuid::Uuid;

const QM: &str = "/usr/sbin/qm";
const SYSTEMCTL: &str = "/usr/bin/systemctl";
pub(crate) const LOCAL_AUTHORITY: &str =
    "/etc/homelab-updates/maintenance-local-targets.json";
pub(crate) const HA_AUTHORITY: &str = "/etc/homelab-updates/maintenance-ha-targets.json";
pub(crate) const AUTHORITY: &str = "/etc/homelab-updates/maintenance-targets.json";

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Intent {
    id: Uuid,
    #[serde(skip_serializing_if = "Option::is_none")]
    scope: Option<Scope>,
    authority: Value,
    unit: Option<String>,
    boot_id: Uuid,
    invocation_id: Option<String>,
    required_only: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    idle_only: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    receiver_version: Option<String>,
    was_required: bool,
    expires: i64,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Scope {
    Local,
    #[serde(rename = "home-assistant")]
    HomeAssistant,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Recipe {
    kind: String,
    #[serde(default)]
    worker_independent: bool,
    #[serde(default)]
    home_assistant: bool,
    #[serde(default)]
    physical_node: bool,
    #[serde(default)]
    restart_reported_services: bool,
    proxmox: Option<Guest>,
    service: Option<String>,
    health: Vec<String>,
    preflight: Option<Vec<String>>,
}
#[derive(Deserialize)]
struct Guest {
    vmid: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StateRequest {
    unit: Option<String>,
}

fn unit_name(s: &str) -> bool {
    static NAME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"^(?:[A-Za-z0-9:_.@-]|\\x[0-9a-fA-F]{2})+\.service$").unwrap()
    });
    s.len() <= 255 && NAME.is_match(s)
}
fn fields(output: &str) -> BTreeMap<&str, &str> {
    output
        .lines()
        .filter_map(|line| line.split_once('='))
        .collect()
}

/// Starts the guest once it has stopped, for a reboot that Proxmox abandoned while the
/// guest was still shutting down.
async fn start_stopped(id: &str) -> Result<()> {
    for _ in 0..30 {
        let (code, status) = command::capture_with_timeout(
            QM,
            ["status", id],
            false,
            Duration::from_secs(15),
        )
        .await?;
        if code.success() && status.trim() == "status: stopped" {
            let (code, _) = command::capture_with_timeout(
                QM,
                ["start", id],
                false,
                Duration::from_secs(60),
            )
            .await?;
            return if code.success() {
                Ok(())
            } else {
                Err("restart_unconfirmed".into())
            };
        }
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
    Err("restart_unconfirmed".into())
}

#[derive(Clone, Copy)]
enum Location {
    Local,
    Guest(u32),
}
impl Location {
    async fn run(self, argv: &[&str], timeout: u64) -> Result<String> {
        let (&exe, args) = argv.split_first().ok_or("missing_check")?;
        if !Path::new(exe).is_absolute() {
            return Err("invalid_check".into());
        }
        let (code, text) = match self {
            Self::Local => {
                command::capture_with_timeout(
                    exe,
                    args,
                    false,
                    Duration::from_secs(timeout),
                )
                .await?
            }
            Self::Guest(vmid) => {
                let vmid = vmid.to_string();
                let timeout_arg = timeout.to_string();
                let args = ["guest", "exec", &vmid, "--timeout", &timeout_arg, "--"]
                    .into_iter()
                    .chain(argv.iter().copied());
                let (code, output) = command::capture_with_timeout(
                    QM,
                    args,
                    false,
                    Duration::from_secs(timeout + 8),
                )
                .await?;
                if !code.success() {
                    return Err("guest_unavailable".into());
                }
                let v: Value = serde_json::from_str(&output)?;
                if !(v["exited"] == 1 || v["exited"] == true)
                    || v["exitcode"].as_i64() != Some(0)
                    || v.get("out-truncated").is_some_and(|v| v != false && v != 0)
                {
                    return Err("guest_check_failed".into());
                }
                return Ok(v
                    .get("out-data")
                    .map(|v| v.as_str().ok_or("guest_output"))
                    .transpose()?
                    .unwrap_or("")
                    .trim()
                    .to_owned());
            }
        };
        if !code.success() {
            return Err("maintenance_check_failed".into());
        }
        Ok(text.trim().to_owned())
    }
    async fn identity(self, unit: Option<&str>) -> Result<Identity> {
        let boot = self
            .run(&["/usr/bin/cat", "/proc/sys/kernel/random/boot_id"], 8)
            .await?;
        let boot_id = Uuid::parse_str(&boot)?;
        if boot_id.is_nil() || boot_id.to_string() != boot {
            return Err("boot_id".into());
        }
        let invocation_id = match unit {
            None => None,
            Some("systemd-manager") => Some(boot_id.simple().to_string()),
            Some(name) if unit_name(name) => {
                let s = self
                    .run(
                        &[
                            SYSTEMCTL,
                            "show",
                            "-p",
                            "ActiveState",
                            "-p",
                            "InvocationID",
                            "--",
                            name,
                        ],
                        10,
                    )
                    .await?;
                let f = fields(&s);
                f.get("InvocationID")
                    .filter(|v| f.get("ActiveState") == Some(&"active") && invocation(v))
                    .map(|v| v.to_string())
            }
            _ => return Err("invalid_service".into()),
        };
        Ok(Identity {
            boot_id,
            invocation_id,
        })
    }
    async fn check(self, argv: &[String]) -> Result<()> {
        self.run(&argv.iter().map(String::as_str).collect::<Vec<_>>(), 15)
            .await?;
        Ok(())
    }
    /// What `needrestart` reports, without the units a restart cannot bring up to date.
    ///
    /// A unit with `KillMode=process` keeps its other processes through a restart, as
    /// containerd keeps the shims of running containers. Those hold the earlier files
    /// until they end, so the unit stays listed however often it restarts. It counts
    /// only while its main process, the one a restart replaces, runs earlier files.
    async fn required(self, timeout: u64) -> Result<report::Requirements> {
        let raw = self
            .run(&["/usr/sbin/needrestart", "-b", "-r", "l"], timeout)
            .await?;
        let mut report = report::Requirements::parse(&raw)?;
        let mut units = BTreeSet::new();
        for unit in std::mem::take(&mut report.units) {
            if !self.outlived(&unit).await {
                units.insert(unit);
            }
        }
        report.units = units;
        Ok(report)
    }
    /// Whether the unit's main process is current and a restart leaves the rest running.
    /// A failed probe keeps the unit listed.
    async fn outlived(self, unit: &str) -> bool {
        if !unit_name(unit) {
            return false;
        }
        let Ok(shown) = self
            .run(
                &[
                    SYSTEMCTL, "show", "-p", "KillMode", "-p", "MainPID", "--", unit,
                ],
                8,
            )
            .await
        else {
            return false;
        };
        let shown = fields(&shown);
        let pid = shown
            .get("MainPID")
            .and_then(|pid| pid.parse::<u32>().ok())
            .filter(|pid| *pid > 0);
        let Some(pid) = pid.filter(|_| shown.get("KillMode") == Some(&"process")) else {
            return false;
        };
        // Counts the program and library files the process runs that were replaced.
        let earlier = r"$2 ~ /x/ && $6 ~ /^\// && $6 !~ /^\/(dev|run|tmp|memfd:|SYSV)/ && /\(deleted\)$/ { n++ } END { print n + 0 }";
        self.run(&["/usr/bin/awk", earlier, &format!("/proc/{pid}/maps")], 8)
            .await
            .is_ok_and(|count| count == "0")
    }
    async fn pending(self, unit: &str) -> Result<bool> {
        let report = self.required(30).await?;
        let names = if unit == "systemd-manager" {
            String::new()
        } else {
            self.run(
                &[SYSTEMCTL, "show", "-p", "Names", "--value", "--", unit],
                8,
            )
            .await?
        };
        Ok(report.units.contains(unit)
            || names
                .split_whitespace()
                .any(|name| report.units.contains(name)))
    }
}
#[derive(Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Identity {
    boot_id: Uuid,
    invocation_id: Option<String>,
}
pub async fn local_state(req: StateRequest) -> Result<Value> {
    Ok(serde_json::to_value(
        Location::Local.identity(req.unit.as_deref()).await?,
    )?)
}

fn local_recipes() -> Result<Vec<Recipe>> {
    let path = Path::new(LOCAL_AUTHORITY);
    files::trusted_ancestors(path)?;
    Ok(serde_json::from_slice(&files::read(path, 512_000)?)?)
}

#[derive(PartialEq)]
pub(crate) struct DnsActivation {
    identity: Identity,
    peer: Vec<String>,
    pub health: Vec<String>,
}

/// Activation of a DNS binary has the same availability requirements as a restart.
/// Use only the controller's own policy, never a command from the update request.
pub(crate) async fn dns_preflight() -> Result<DnsActivation> {
    const POLICY: &str = "dns_policy_unavailable";
    let mut recipes = local_recipes()
        .map_err(|_| POLICY)?
        .into_iter()
        .filter(|r| r.service.as_deref() == Some("AdGuardHome.service"));
    let recipe = recipes.next().ok_or(POLICY)?;
    let peer = recipe.preflight.ok_or(POLICY)?;
    let absolute =
        |argv: &[String]| argv.first().is_some_and(|exe| Path::new(exe).is_absolute());
    if recipes.next().is_some()
        || recipe.kind != "service"
        || !recipe.worker_independent
        || recipe.home_assistant
        || recipe.proxmox.is_some()
        || !absolute(&peer)
        || !absolute(&recipe.health)
    {
        return Err(POLICY.into());
    }
    Location::Local
        .check(&peer)
        .await
        .map_err(|_| "dns_peer_unavailable")?;
    let identity = Location::Local
        .identity(recipe.service.as_deref())
        .await
        .map_err(|_| "dns_activation_changed")?;
    if identity.invocation_id.is_none() {
        return Err("dns_activation_changed".into());
    }
    Ok(DnsActivation {
        identity,
        peer,
        health: recipe.health,
    })
}

struct Approved {
    recipe: Recipe,
    ha: Option<ha::Authority>,
    location: Location,
    unit: Option<String>,
    configured_services: Vec<String>,
}
impl Intent {
    fn check_deadline(&self) -> Result<()> {
        if chrono::Utc::now().timestamp() >= self.expires {
            return Err("confirmation_expired".into());
        }
        Ok(())
    }
    fn resolve(&self) -> Result<Approved> {
        let local = matches!(self.scope, Some(Scope::Local));
        let mut ha = if matches!(self.scope, Some(Scope::HomeAssistant)) {
            Some(ha::Authority::load()?)
        } else {
            None
        };
        let policies: Vec<Value> = if let Some(policy) = &mut ha {
            std::mem::take(&mut policy.targets)
        } else {
            let file = Path::new(if local { LOCAL_AUTHORITY } else { AUTHORITY });
            files::trusted_ancestors(file)?;
            serde_json::from_slice(&files::read(file, 512_000)?)?
        };
        // The host picks its own bus recipe, so the profile a recipe names is not
        // part of what the operator registered here.
        let registered = |v: &Value| {
            let mut v = v.clone();
            if let Some(fields) = v.as_object_mut() {
                fields.remove("systemBusProfile");
            }
            v
        };
        let mut matches = policies.iter().filter(|p| p["id"] == self.authority["id"]);
        let raw = matches
            .next()
            .filter(|p| registered(p) == registered(&self.authority))
            .ok_or("unregistered_maintenance_recipe")?;
        if matches.next().is_some() {
            return Err("ambiguous_maintenance_recipe".into());
        }
        let mut recipe: Recipe = serde_json::from_value(raw.clone())?;
        if recipe.home_assistant != ha.is_some() {
            return Err("invalid_maintenance_authority".into());
        }
        let loc = if local || ha.is_some() {
            Location::Local
        } else {
            match (&recipe.proxmox, recipe.physical_node) {
                (Some(g), false) if (100..=999999999).contains(&g.vmid) => {
                    Location::Guest(g.vmid)
                }
                (None, true)
                    if recipe.kind == "host"
                        && recipe.service.is_none()
                        && self.unit.is_none() =>
                {
                    Location::Local
                }
                _ => return Err("invalid_controller".into()),
            }
        };
        let unit = match (&self.unit, &recipe.service, recipe.kind.as_str()) {
            (Some(u), None, "host")
                if ha.is_some()
                    && recipe.restart_reported_services
                    && homelab_versions::targets::ha::restartable(u) =>
            {
                Some(u.clone())
            }
            (Some(u), None, "host")
                if ha.is_none()
                    && recipe.restart_reported_services
                    && if local {
                        (unit_name(u) || u == "systemd-manager")
                            && !(network_unit(u) && recipe.proxmox.is_some())
                    } else {
                        network_unit(u)
                    } =>
            {
                Some(u.clone())
            }
            (None, Some(u), "service")
                if unit_name(u)
                    && (self.scope.is_none() || recipe.worker_independent) =>
            {
                Some(u.clone())
            }
            (None, None, "host")
                if !self.required_only
                    && (self.scope.is_none() || recipe.worker_independent) =>
            {
                None
            }
            _ => return Err("unsupported_maintenance_target".into()),
        };
        if self.receiver_version.is_some()
            && !(local
                && self.idle_only == Some(true)
                && self.required_only
                && self.was_required
                && self.receiver_version.as_deref() == Some(env!("CARGO_PKG_VERSION"))
                && recipe.worker_independent
                && recipe.proxmox.is_none()
                && self.unit.as_deref().is_some_and(|unit| {
                    homelab_versions::targets::monitor_receiver(
                        raw["id"].as_str().unwrap_or_default(),
                        raw["connection"].as_str().unwrap_or_default(),
                        unit,
                    )
                })
                && crate::short_hostname()? == "monitor")
        {
            return Err("unverified_receiver_update".into());
        }
        let mut configured_services = Vec::new();
        if local && let Some(reported) = self.unit.as_deref() {
            configured_services = policies
                .iter()
                .filter_map(|p| p["service"].as_str().map(str::to_owned))
                .collect();
            if configured_services.iter().any(|s| s == reported) {
                return Err("configured_service_recipe_required".into());
            }
            if !network_unit(reported) && reported != "dbus.service" {
                recipe.health = vec![
                    SYSTEMCTL.into(),
                    "is-active".into(),
                    "--".into(),
                    reported.into(),
                ];
            }
        }
        if self.boot_id.is_nil()
            || self.id.is_nil()
            || unit.is_some() != self.invocation_id.is_some()
            || self
                .invocation_id
                .as_deref()
                .is_some_and(|s| !invocation(s))
        {
            return Err("invalid_maintenance_identity".into());
        }
        Ok(Approved {
            recipe,
            ha,
            location: loc,
            unit,
            configured_services,
        })
    }
    fn expected(&self) -> Identity {
        Identity {
            boot_id: self.boot_id,
            invocation_id: self.invocation_id.clone(),
        }
    }
}

impl Approved {
    fn system_bus(&self) -> bool {
        self.ha.is_none()
            && matches!(self.location, Location::Local)
            && self.unit.as_deref() == Some("dbus.service")
    }
    async fn prepare(&self, request: &Intent, operator: Option<u32>) -> Result<Value> {
        if let Some(ha) = &self.ha {
            return ha.prepare(request, self.unit.as_deref()).await;
        }
        let loc = self.location;
        if loc.identity(self.unit.as_deref()).await? != request.expected() {
            return Err("maintenance_identity_changed".into());
        }
        if let Some(unit) = self.unit.as_deref() {
            if unit != "systemd-manager" {
                let text=loc.run(&[SYSTEMCTL,"show","--all","-p","Id,Names,ActiveState,SubState,CanStart,CanStop,RefuseManualStart,RefuseManualStop,Type,MainPID,InvocationID","--",unit],10).await?;
                let f = fields(&text);
                let canonical = f
                    .get("Id")
                    .copied()
                    .filter(|s| unit_name(s))
                    .ok_or("unknown_unit")?;
                if canonical == physical::SCHEDULER
                    && (unit != canonical || !matches!(loc, Location::Local))
                {
                    return Err("local_canonical_scheduler_required".into());
                }
                if matches!(canonical, "dbus.service" | "dbus-broker.service")
                    && !(self.system_bus()
                        && matches!(request.scope, Some(Scope::Local))
                        && request.unit.as_deref() == Some(canonical)
                        && request.unit.as_deref() == Some("dbus.service"))
                {
                    return Err("system_bus_requires_recovery".into());
                }
                if request.unit.is_some() {
                    if request.idle_only == Some(true)
                        && request.unit.as_deref() != Some(canonical)
                    {
                        return Err("reported_service_changed".into());
                    }
                    if request.scope.is_some()
                        && self.recipe.proxmox.is_some()
                        && network_unit(canonical)
                    {
                        return Err("controller_required".into());
                    }
                    if self.configured_services.iter().any(|s| {
                        s == canonical
                            || f.get("Names")
                                .into_iter()
                                .flat_map(|s| s.split_whitespace())
                                .any(|n| n == s)
                    }) {
                        return Err("configured_service_recipe_required".into());
                    }
                    if f.get("ActiveState") != Some(&"active")
                        || f.get("SubState") != Some(&"running")
                        || f.get("CanStart") != Some(&"yes")
                        || f.get("CanStop") != Some(&"yes")
                        || f.get("RefuseManualStart") != Some(&"no")
                        || f.get("RefuseManualStop") != Some(&"no")
                        || f.get("Type")
                            .is_none_or(|v| v.is_empty() || *v == "oneshot")
                        || f.get("MainPID")
                            .and_then(|s| s.parse::<u32>().ok())
                            .unwrap_or(0)
                            == 0
                        || f.get("InvocationID").copied()
                            != request.invocation_id.as_deref()
                    {
                        return Err("reported_service_changed".into());
                    }
                    if matches!(canonical, "ssh.service" | "sshd.service") {
                        loc.run(&["/usr/sbin/sshd", "-t"], 10).await?;
                    }
                }
            }
            if (request.required_only || request.unit.is_some())
                && !loc.pending(unit).await?
            {
                return Err("no_longer_required".into());
            }
        }
        let guests = if self.system_bus() {
            let snapshot = bus::inspect(
                bus::Profile::local()?,
                operator.ok_or("missing_bus_operator")?,
            )
            .await?;
            if Some(snapshot.invocation()) != request.invocation_id.as_deref() {
                return Err("maintenance_identity_changed".into());
            }
            serde_json::to_value(snapshot)?
        } else if request.scope.is_none() && matches!(loc, Location::Local) {
            json!(physical::prepare().await?)
        } else {
            Value::Null
        };
        // Run the peer check after slow inspections such as listing every PVE guest.
        if let Some(argv) = &self.recipe.preflight {
            loc.check(argv).await?;
        }
        if loc.identity(self.unit.as_deref()).await? != request.expected() {
            return Err("maintenance_identity_changed".into());
        }
        Ok(guests)
    }
    async fn dispatch(&self, baseline: &Value, intent: &Intent) -> Result<()> {
        if self.system_bus() {
            return bus::dispatch(&serde_json::from_value(baseline.clone())?, intent)
                .await;
        }
        if let Some(ha) = &self.ha {
            return ha.dispatch(self.unit.as_deref(), intent).await;
        }
        intent.check_deadline()?;
        match (self.location, self.unit.as_deref()) {
            (loc, Some("systemd-manager")) => {
                loc.run(&[SYSTEMCTL, "daemon-reexec"], 90).await?;
            }
            (loc, Some(u)) => {
                loc.run(&[SYSTEMCTL, "try-restart", "--", u], 120).await?;
            }
            (Location::Guest(id), None) => {
                let id = id.to_string();
                let (code, _) = command::capture_with_timeout(
                    QM,
                    ["reboot", &id, "--timeout", "180"],
                    false,
                    Duration::from_secs(195),
                )
                .await?;
                if !code.success() {
                    // `qm reboot` gives up when the guest takes longer to stop, and a
                    // guest that stops after that stays powered off.
                    start_stopped(&id).await?;
                }
            }
            (Location::Local, None) => {
                Location::Local
                    .run(&[SYSTEMCTL, "--no-block", "reboot"], 15)
                    .await?;
            }
        }
        Ok(())
    }
    async fn recovered(
        &self,
        request: &Intent,
        guests: &Value,
        confirmed: bool,
    ) -> Result<Identity> {
        if let Some(ha) = &self.ha {
            return ha.recovered(request, self.unit.as_deref()).await;
        }
        let loc = self.location;
        let unit = self.unit.as_deref();
        let now = loc.identity(unit).await?;
        let changed = match unit {
            None => now.boot_id != request.boot_id,
            Some("systemd-manager") => now.boot_id == request.boot_id,
            Some(_) => {
                now.boot_id == request.boot_id
                    && now.invocation_id.is_some()
                    && now.invocation_id != request.invocation_id
            }
        };
        if !changed {
            return Err("restart_unconfirmed".into());
        }
        if self.system_bus() {
            bus::restored(&serde_json::from_value(guests.clone())?, confirmed).await?;
        } else if request.scope.is_none() && matches!(loc, Location::Local) {
            physical::recover(guests).await?;
        }
        if request.receiver_version.is_some() {
            receiver::verify(now.invocation_id.as_deref(), false).await?;
        } else if request.idle_only == Some(true)
            && !self.system_bus()
            && let Some(client) = &request.unit
        {
            bus::check_client(client, bus::login_uid()?).await?;
        }
        loc.check(&self.recipe.health).await?;
        if let Some(u) = unit
            && (request.unit.is_some()
                || request.required_only
                || request.was_required
                || u == "systemd-manager")
            && loc.pending(u).await?
        {
            return Err("restart_still_required".into());
        }
        if loc.identity(unit).await? != now {
            return Err("maintenance_identity_changed".into());
        }
        Ok(now)
    }
}
