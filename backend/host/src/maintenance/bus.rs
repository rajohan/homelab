//! Classic system bus recovery for qualified headless host profiles.
mod clients;
mod profile;
mod recovery;
mod system;
use super::{Result, SYSTEMCTL, command, fields, invocation, unit_name};
pub(super) use recovery::{dispatch, restored};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

const BUS: &str = "dbus.service";
const LOGIN: &str = "systemd-logind.service";
const NAMES: [&str; 3] = [
    "org.freedesktop.DBus",
    "org.freedesktop.login1",
    "org.freedesktop.systemd1",
];
type Names = BTreeSet<String>;
type Users = BTreeMap<String, u32>;

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
pub(super) enum Profile {
    #[default]
    #[serde(rename = "debian")]
    Debian,
    #[serde(rename = "ubuntu-main")]
    Main,
    #[serde(rename = "debian-sentinel")]
    Sentinel,
    #[serde(rename = "debian-networkd")]
    Networkd,
    #[serde(rename = "debian-edge")]
    Edge,
    #[serde(rename = "debian-mesh")]
    Mesh,
}
impl Profile {
    /// The recipe for the host this runs on. The release carries it, so a new
    /// recipe needs no change to the operator's own files on the host.
    pub(super) fn local() -> Result<Self> {
        Ok(match crate::short_hostname()?.as_str() {
            "main" => Self::Main,
            "sentinel" => Self::Sentinel,
            "db" | "monitor" | "nextcloud" => Self::Networkd,
            "edge" => Self::Edge,
            "mesh" => Self::Mesh,
            _ => Self::Debian,
        })
    }
}
#[derive(Serialize, Deserialize)]
pub(super) struct Baseline {
    profile: Profile,
    bus: String,
    invocation: String,
    login: String,
    users: Users,
    clients: Names,
    inhibitors: Names,
    auxiliaries: Names,
    health: profile::Health,
}
#[derive(Deserialize)]
struct Connection {
    name: String,
    pid: Option<u32>,
    unit: Option<String>,
    process: Option<String>,
}
fn require(ok: bool, why: &'static str) -> Result<()> {
    if !ok {
        return Err(why.into());
    }
    Ok(())
}
async fn run(exe: &str, args: &[&str]) -> Result<String> {
    let (status, text) =
        command::capture_with_timeout(exe, args, false, Duration::from_secs(5)).await?;
    require(status.success() && text.len() <= 262144, "unavailable")?;
    Ok(text.trim().to_owned())
}
async fn properties(unit: &str, keys: &[&str]) -> Result<BTreeMap<String, String>> {
    let text = run(
        SYSTEMCTL,
        &[
            "show",
            "--all",
            &format!("--property={}", keys.join(",")),
            "--",
            unit,
        ],
    )
    .await?;
    let values = fields(&text);
    require(keys.iter().all(|k| values.contains_key(k)), "unavailable")?;
    Ok(values
        .into_iter()
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect())
}
async fn connections() -> Result<Vec<Connection>> {
    let (status, text, pid) = command::capture_identified(
        "/usr/bin/busctl",
        ["--system", "--timeout=3", "--json=short", "list"],
        false,
        Duration::from_secs(5),
        None,
    )
    .await?;
    require(status.success() && text.len() <= 262144, "unavailable")?;
    let mut rows: Vec<Connection> = serde_json::from_str(&text)?;
    rows.retain(|r| r.pid.is_some_and(|p| p != pid));
    Ok(rows)
}
async fn id() -> Result<String> {
    let raw = run(
        "/usr/bin/busctl",
        &[
            "--system",
            "--timeout=3",
            "call",
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "GetId",
        ],
    )
    .await?;
    let id = raw
        .strip_prefix("s \"")
        .and_then(|s| s.strip_suffix('"'))
        .filter(|s| invocation(s))
        .ok_or("unavailable")?;
    Ok(id.to_owned())
}
async fn login(method: &'static str, json: bool) -> Result<String> {
    let mut args = vec!["--system", "--timeout=3", "--auto-start=no"];
    if json {
        args.push("--json=short");
    }
    args.extend([
        "call",
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
        method,
    ]);
    run("/usr/bin/busctl", &args).await
}
pub(super) fn login_uid() -> Result<u32> {
    Ok(std::fs::read_to_string("/proc/self/loginuid")?
        .trim()
        .parse()?)
}
async fn user_units(uid: u32, profile: Profile) -> Result<Names> {
    let mut allowed = Names::new();
    if uid < 1000 {
        allowed.insert(format!("user@{uid}.service"));
    }
    let rows: Vec<Value> = serde_json::from_str(
        &run("/usr/bin/loginctl", &["--json=short", "list-sessions"]).await?,
    )?;
    for row in rows {
        let num = row["uid"].as_u64().ok_or("sessions")?;
        require(
            ["tty", "seat"]
                .iter()
                .all(|k| row[k].is_null() || row[k] == ""),
            "sessions",
        )?;
        if num == u64::from(uid) && num < 1000 {
            continue;
        }
        require(
            profile == Profile::Main && (1000..60000).contains(&num),
            "sessions",
        )?;
        if row["class"] != "manager" {
            let session = row["session"]
                .as_str()
                .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                .ok_or("sessions")?;
            require(row["class"] == "user", "sessions")?;
            let text = run(
                "/usr/bin/loginctl",
                &[
                    "show-session",
                    "--all",
                    "-p",
                    "User",
                    "-p",
                    "Remote",
                    "-p",
                    "Service",
                    "-p",
                    "Type",
                    "-p",
                    "TTY",
                    "-p",
                    "Seat",
                    "--",
                    session,
                ],
            )
            .await?;
            let f = fields(&text);
            let id = num.to_string();
            require(
                f.len() == 6
                    && [
                        ("User", id.as_str()),
                        ("Remote", "yes"),
                        ("Service", "sshd"),
                        ("Type", "tty"),
                        ("TTY", ""),
                        ("Seat", ""),
                    ]
                    .iter()
                    .all(|(k, v)| f.get(k) == Some(v)),
                "sessions",
            )?;
        }
        allowed.insert(format!("user@{num}.service"));
    }
    Ok(allowed)
}
async fn active_names(allowed: &Names) -> Result<()> {
    let active = run(
        SYSTEMCTL,
        &[
            "list-units",
            "--no-legend",
            "--no-pager",
            "--plain",
            "--state=active",
            "--type=service",
        ],
    )
    .await?;
    let units: Vec<_> = active
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    require(
        (1..=1024).contains(&units.len()) && units.iter().all(|s| unit_name(s)),
        "unavailable",
    )?;
    for batch in units.chunks(64) {
        let mut args = vec!["show", "-p", "BusName", "--value", "--"];
        args.extend_from_slice(batch);
        let names = run(SYSTEMCTL, &args).await?;
        require(
            names.lines().all(|s| s.is_empty() || allowed.contains(s)),
            "clients",
        )?;
    }
    Ok(())
}
pub(super) async fn inspect(profile: Profile, operator: u32) -> Result<Baseline> {
    system::implementation(profile).await?;
    let bus = properties(
        BUS,
        &[
            "Id",
            "ActiveState",
            "InvocationID",
            "MainPID",
            "RequiredBy",
            "BoundBy",
            "ConsistsOf",
            "PropagatesStopTo",
            "RefuseManualStart",
            "RefuseManualStop",
        ],
    )
    .await?;
    require(
        bus["Id"] == BUS
            && bus["ActiveState"] == "active"
            && invocation(&bus["InvocationID"])
            && system::executable(bus["MainPID"].parse()?, "/usr/bin/dbus-daemon"),
        "implementation",
    )?;
    require(
        bus["BoundBy"]
            == if profile == Profile::Sentinel {
                "NetworkManager.service"
            } else {
                ""
            }
            && ["RequiredBy", "ConsistsOf", "PropagatesStopTo"]
                .iter()
                .all(|k| bus[*k].is_empty())
            && bus["RefuseManualStart"] == "no"
            && bus["RefuseManualStop"] == "no",
        "unit-policy",
    )?;
    let logind = properties(
        LOGIN,
        &[
            "ActiveState",
            "MainPID",
            "InvocationID",
            "RefuseManualStart",
            "RefuseManualStop",
        ],
    )
    .await?;
    require(
        logind["ActiveState"] == "active"
            && invocation(&logind["InvocationID"])
            && logind["RefuseManualStart"] == "no"
            && logind["RefuseManualStop"] == "no",
        "login",
    )?;
    let rows = connections().await?;
    let clients = clients::bind(profile, &rows, true).await?;
    let allowed_users = user_units(operator, profile).await?;
    let (names, users) =
        clients.endpoints(&rows, &allowed_users, logind["MainPID"].parse()?, true)?;
    require(names.iter().map(String::as_str).eq(NAMES), "login")?;
    let mut allowed = names;
    for (unit, name) in profile.clients() {
        if clients.ready.contains(*unit) && !name.is_empty() {
            allowed.insert((*name).into());
        }
    }
    active_names(&allowed).await?;
    for (unit, pid) in &users {
        require(
            *pid > 1
                && properties(unit, &["MainPID"]).await?["MainPID"] == pid.to_string()
                && system::executable(*pid, "/usr/lib/systemd/systemd"),
            "clients",
        )?;
    }
    let inhibitors = clients.inhibitors(profile).await?;
    require(
        profile != Profile::Sentinel
            || profile.required().iter().all(|u| inhibitors.contains(*u)),
        "inhibitors",
    )?;
    let auxiliaries = profile.policies(&clients.ready).await?;
    let health = profile.health().await?;
    login("ListSessions", false).await?;
    Ok(Baseline {
        profile,
        bus: id().await?,
        invocation: bus["InvocationID"].clone(),
        login: logind["InvocationID"].clone(),
        users,
        clients: clients.recoverable(),
        inhibitors,
        auxiliaries,
        health,
    })
}
// A client restart alone must preserve the rest of Main's bus. In particular the
// shutdown helper must still hold its delay inhibitor after it reconnects.
pub(super) async fn check_client(unit: &str, operator: u32) -> Result<()> {
    let state = inspect(Profile::Main, operator).await?;
    require(state.clients.contains(unit), "clients")?;
    require(
        unit != "unattended-upgrades.service" || state.inhibitors.contains(unit),
        "inhibitors",
    )
}

pub(super) async fn eligibility(profile: Result<Profile>) -> &'static str {
    let result = async { inspect(profile?, login_uid()?).await }.await;
    match result {
        Ok(_) => "qualified",
        Err(e) => [
            "implementation",
            "unit-policy",
            "clients",
            "login",
            "sessions",
            "inhibitors",
            "network",
            "ups",
            "workloads",
        ]
        .into_iter()
        .find(|s| *s == e.to_string())
        .unwrap_or("unavailable"),
    }
}

impl Baseline {
    pub(super) fn invocation(&self) -> &str {
        &self.invocation
    }
}
pub(super) async fn proof() -> Result<[String; 2]> {
    let first = id().await?;
    let invocation_id = properties(BUS, &["InvocationID"]).await?["InvocationID"].clone();
    require(
        invocation(&invocation_id) && id().await? == first,
        "identity",
    )?;
    Ok([first, invocation_id])
}
pub(super) fn registered_profile() -> Result<Profile> {
    let recipes = super::local_recipes()?;
    require(
        recipes.iter().any(|r| {
            r.kind == "host" && r.restart_reported_services && !r.home_assistant
        }),
        "unavailable",
    )?;
    Profile::local()
}
