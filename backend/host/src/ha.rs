use crate::{Result, command};
use homelab_versions::targets::ha;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::HashSet, time::Duration};
use tokio::time::Instant;

mod app;
mod card;
pub mod maintenance;
mod programs;
#[cfg(target_os = "linux")]
mod terminal;
#[cfg(target_os = "linux")]
pub(crate) use terminal::restore as restore_terminal;
pub mod update;
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Guest {
    vmid: u16,
    guest: String,
}

pub struct Session {
    vmid: String,
    name: String,
    deadline: Instant,
}
impl Session {
    pub fn new(request: Guest, duration: Duration) -> Result<Self> {
        if !ha::registered_guest(request.vmid, &request.guest) {
            return Err("Unregistered HA guest".into());
        }
        Ok(Self {
            vmid: request.vmid.to_string(),
            name: request.guest,
            deadline: Instant::now() + duration,
        })
    }
    fn remaining(&self) -> Result<Duration> {
        let t = self.deadline.saturating_duration_since(Instant::now());
        if t.is_zero() {
            return Err("Home Assistant operation timed out".into());
        }
        Ok(t)
    }
    async fn qm(&self, args: &[&str]) -> Result<String> {
        let (status, output) =
            command::capture_with_timeout("/usr/sbin/qm", args, false, self.remaining()?)
                .await?;
        if !status.success() {
            return Err("Home Assistant guest operation unavailable".into());
        }
        Ok(output)
    }
    pub async fn verify_guest(&self) -> Result<()> {
        let config = self.qm(&["config", &self.vmid, "--current"]).await?;
        if !config
            .lines()
            .filter_map(|s| s.strip_prefix("name: "))
            .eq([self.name.as_str()])
        {
            return Err("Home Assistant guest identity changed".into());
        }
        Ok(())
    }
    pub async fn guest(&self, argv: &[&str]) -> Result<String> {
        let t = self.remaining()?.as_secs().clamp(1, 90).to_string();
        let mut args = vec!["guest", "exec", &self.vmid, "--timeout", &t, "--"];
        args.extend_from_slice(argv);
        let output: Value = serde_json::from_str(&self.qm(&args).await?)?;
        if !matches!(&output["exited"],v if *v==true || v.as_i64()==Some(1))
            || output["exitcode"].as_i64() != Some(0)
            || output["out-truncated"] == true
            || output["out-truncated"].as_i64() == Some(1)
        {
            return Err("Guest command did not complete successfully".into());
        }
        Ok(output["out-data"].as_str().unwrap_or("").into())
    }
    pub async fn cli(&self, args: &[&str]) -> Result<Value> {
        let mut argv = vec!["/usr/bin/ha"];
        argv.extend_from_slice(args);
        argv.push("--raw-json");
        let mut result: Value = serde_json::from_str(&self.guest(&argv).await?)?;
        if result["result"] != "ok" || !result["data"].is_object() {
            return Err("Supervisor did not confirm the request".into());
        }
        Ok(result["data"].take())
    }
    pub(crate) async fn core_ready(&self, tls_server_name: Option<&str>) -> Result<()> {
        let info = self.cli(&["core", "info"]).await?;
        let port = info["port"]
            .as_u64()
            .filter(|p| (1..=65535).contains(p))
            .ok_or("invalid_ha_core_port")?;
        let tls = info["ssl"].as_bool().ok_or("invalid_ha_core_transport")?;
        let mut args = vec![
            "/usr/bin/curl",
            "--disable",
            "--noproxy",
            "*",
            "--silent",
            "--fail",
            "--max-time",
            "4",
            "--max-filesize",
            "32768",
        ];
        let host = tls_server_name.unwrap_or("127.0.0.1");
        let mapping = format!("{host}:{port}:127.0.0.1");
        let endpoint = if tls {
            args.extend(["--resolve", &mapping]);
            format!("https://{host}:{port}/manifest.json")
        } else {
            format!("http://127.0.0.1:{port}/manifest.json")
        };
        args.push(&endpoint);
        let manifest: Value = serde_json::from_str(&self.guest(&args).await?)?;
        if !manifest["start_url"].is_string()
            || !manifest["icons"].as_array().is_some_and(|a| !a.is_empty())
        {
            return Err("ha_core_unavailable".into());
        }
        Ok(())
    }
    pub async fn container(&self, args: &[&str]) -> Result<String> {
        let mut argv = vec!["/usr/bin/docker", "exec", "homeassistant"];
        argv.extend_from_slice(args);
        self.guest(&argv).await
    }
}
fn valid_version(s: &str) -> bool {
    (1..=100).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".+_~-".contains(&c))
}
fn nonempty(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(x) => *x,
        Value::String(s) => !s.is_empty(),
        Value::Number(n) => n.as_i64() != Some(0),
        _ => true,
    }
}
fn item(id: &str, name: &str, kind: &str, info: &Value) -> Result<Value> {
    let installed = info["version"]
        .as_str()
        .filter(|s| valid_version(s))
        .ok_or("Missing installed Home Assistant version")?;
    let available = info["version_latest"].as_str().filter(|s| {
        valid_version(s) && info["update_available"].as_bool() == Some(*s != installed)
    });
    let held = nonempty(&info["detached"])
        || info["available"] == false
        || nonempty(&info["version_pending"]);
    let status = match available {
        Some(s) if s != installed => "available",
        Some(_) => "current",
        None => "unknown",
    };
    Ok(
        json!({"id":id,"name":name,"kind":kind,"installed":installed,"available":available,"status":status,"held":held,"candidateVerified":available.is_some()}),
    )
}

async fn local_inventory(session: &Session, mut data: Value) -> Result<Value> {
    session.verify_guest().await?;
    if let Some(card) = card::observe(session).await {
        data["items"]
            .as_array_mut()
            .expect("inventory array")
            .push(card);
    }
    let programs = programs::observe(session, None).await;
    data["items"]
        .as_array_mut()
        .expect("inventory array")
        .extend(programs.into_iter().chain(app::observe(session).await));
    // Optional providers report unknown per item. An exhausted guest budget,
    // however, means we did not finish checking the host.
    if session.remaining().is_err() {
        data["complete"] = false.into();
    }
    Ok(data)
}

struct Addon<'a> {
    slug: &'a str,
    name: &'a str,
    info: &'a Value,
}

/// Supervisor reports the same identities for inventory and maintenance. Only
/// maintenance needs state, and local apps have their own update provider.
fn addons(response: &Value) -> Result<Vec<Addon<'_>>> {
    let rows = response["addons"]
        .as_array()
        .filter(|rows| rows.len() <= ha::MAX_ADDONS)
        .ok_or("incomplete_ha_components")?;
    let mut slugs = HashSet::new();
    let mut addons = Vec::with_capacity(rows.len());
    for info in rows {
        let slug = info["slug"]
            .as_str()
            .filter(|s| ha::valid_slug(s))
            .ok_or("invalid_ha_addon")?;
        let name = info["name"]
            .as_str()
            .filter(|n| {
                !n.trim().is_empty()
                    && n.chars().count() <= 160
                    && !n.chars().any(char::is_control)
            })
            .ok_or("invalid_ha_addon")?;
        if !slugs.insert(slug) {
            return Err("duplicate_ha_addon".into());
        }
        addons.push(Addon { slug, name, info });
    }
    Ok(addons)
}

async fn supervisor_inventory(session: &Session) -> Result<Value> {
    session.verify_guest().await?;
    let core = session.cli(&["core", "info"]).await?;
    let os = session.cli(&["os", "info"]).await?;
    let supervisor = session.cli(&["supervisor", "info"]).await?;
    let response = session.cli(&["apps", "list"]).await?;
    let mut items = vec![
        item("ha:core", "Home Assistant Core", "application", &core)?,
        item("ha:os", "Home Assistant OS", "os", &os)?,
        item(
            "ha:supervisor",
            "Home Assistant Supervisor",
            "application",
            &supervisor,
        )?,
    ];
    for addon in addons(&response)?
        .into_iter()
        .filter(|a| !app::local(a.info))
    {
        items.push(item(
            &format!("ha:addon:{}", addon.slug),
            addon.name,
            "application",
            addon.info,
        )?);
    }
    let complete =
        supervisor["healthy"] == true && items.iter().all(|i| i["status"] != "unknown");
    Ok(json!({"items":items,"complete":complete}))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Inventory {
    vmid: u16,
    guest: String,
    item: Option<String>,
}

pub async fn observe(request: Inventory) -> Result<Value> {
    let guest = Guest {
        vmid: request.vmid,
        guest: request.guest,
    };
    let session = Session::new(guest.clone(), ha::INVENTORY_PHASE)?;
    session.verify_guest().await?;
    // Supervisor's refresh-updates does not supply these local candidates.
    // Return a distinct shape so a partial reading can never replace inventory.
    if let Some(id) = request.item {
        if session.cli(&["supervisor", "info"]).await?["healthy"] != true {
            return Err("unhealthy_ha_supervisor".into());
        }
        let item = match id.as_str() {
            app::ID => app::observe(&session).await,
            "ha:card:bubble-card" => card::observe(&session).await,
            _ if programs::known(&id) => programs::observe(&session, Some(&id))
                .await
                .into_iter()
                .next(),
            _ => return Err("invalid_ha_item".into()),
        };
        return Ok(json!({"item":item}));
    }
    // A slow store refresh (including its retry) must not consume the time
    // for reading local files, checksums and the installed Alloy image.
    let data = refresh_supervisor(&session).await?;
    let local = Session::new(guest, ha::INVENTORY_PHASE)?;
    local_inventory(&local, data).await
}

async fn refresh_supervisor(session: &Session) -> Result<Value> {
    let mut refreshed = false;
    for attempt in 0..2 {
        let result = async {
            if !refreshed {
                session.cli(&["refresh-updates"]).await?;
                refreshed = true;
            }
            supervisor_inventory(session).await
        }
        .await;
        if result.is_ok()
            || attempt == 1
            || session.remaining()? < Duration::from_secs(10)
        {
            return result;
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
        session.verify_guest().await?;
    }
    unreachable!()
}
