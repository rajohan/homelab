use super::{Guest, Session, maintenance, nonempty, supervisor_inventory, valid_version};
use crate::Result;
use homelab_versions::targets::ha::{addon_slug, valid_hostname};
use serde::Deserialize;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::time::{Instant, sleep_until};

#[derive(PartialEq, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Manual,
    Automatic,
    Latest,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    guest: Guest,
    item: String,
    installed: String,
    available: String,
    mode: Mode,
    tls_server_name: Option<String>,
    checksum: Option<String>,
    preview: Option<homelab_versions::preview::Archives>,
}

struct Component<'a> {
    section: &'static str,
    addon: Option<&'a str>,
}
impl<'a> Component<'a> {
    fn new(id: &'a str) -> Result<Self> {
        let section = match id {
            "ha:os" => "os",
            "ha:core" => "core",
            "ha:supervisor" => "supervisor",
            _ => {
                let slug = addon_slug(id).ok_or("unknown_ha_component")?;
                return Ok(Self {
                    section: "apps",
                    addon: Some(slug),
                });
            }
        };
        Ok(Self {
            section,
            addon: None,
        })
    }
    fn latest(&self) -> bool {
        matches!(self.section, "apps" | "supervisor")
    }
    fn args(&self, cmd: &'static str) -> Vec<&str> {
        let mut args = vec![self.section, cmd];
        args.extend(self.addon);
        args
    }
    async fn initial(&self, session: &Session, req: &Request) -> Result<Value> {
        let inventory = supervisor_inventory(session).await?;
        let item = inventory["items"]
            .as_array()
            .and_then(|rows| rows.iter().find(|r| r["id"] == req.item))
            .ok_or("ha_candidate_changed")?;
        if inventory["complete"] != true
            || item["candidateVerified"] != true
            || item["held"] == true
            || item["status"] != "available"
            || item["available"] != req.available
            || item["installed"] != req.installed
            || req.mode == Mode::Automatic
                && !matches!(homelab_versions::change(item), "minor" | "patch")
        {
            return Err("ha_candidate_changed".into());
        }
        let info = session.cli(&self.args("info")).await?;
        if info["version"] != req.installed
            || info["version_latest"] != req.available
            || info["update_available"] != true
            || nonempty(&info["version_pending"])
            || nonempty(&info["detached"])
            || info["available"] == false
            || self.addon.is_some_and(|slug| {
                info["slug"] != slug
                    || !matches!(info["state"].as_str(), Some("stopped" | "started"))
            })
        {
            return Err("ha_candidate_changed".into());
        }
        Ok(info["state"].clone())
    }
    async fn observe(
        &self,
        session: &Session,
        req: &Request,
        initial: &Value,
    ) -> Result<Observation> {
        session.verify_guest().await?;
        let info = session.cli(&self.args("info")).await?;
        if self.section == "os" && info["version_pending"] == req.available {
            return Ok(Observation::RebootPending);
        }
        let installed = info["version"]
            .as_str()
            .filter(|v| valid_version(v))
            .ok_or("ha_update_unverified")?;
        let matching = installed == req.available
            || self.latest()
                && installed != req.installed
                && info["version_latest"] == installed
                && info["update_available"] == false;
        if !matching || nonempty(&info["version_pending"]) {
            return Ok(Observation::Pending);
        }
        if self.section == "os" {
            let slot = info["boot"]
                .as_str()
                .and_then(|s| info["boot_slots"].get(s))
                .ok_or("ha_slot_unverified")?;
            if slot["version"] != installed
                || slot["state"] != "booted"
                || slot["status"] != "good"
            {
                return Ok(Observation::Pending);
            }
        }
        if let Some(slug) = self.addon {
            if info["slug"] != slug || info["state"] != *initial {
                return Ok(Observation::Pending);
            }
            if initial != "stopped"
                && !session.cli(&self.args("stats")).await?["memory_usage"]
                    .as_f64()
                    .is_some_and(|n| n > 0.0)
            {
                return Ok(Observation::Pending);
            }
        }
        if session.cli(&["supervisor", "info"]).await?["healthy"] != true {
            return Ok(Observation::Pending);
        }
        session.core_ready(req.tls_server_name.as_deref()).await?;
        Ok(Observation::Installed(installed.to_owned()))
    }
}
enum Observation {
    Pending,
    RebootPending,
    Installed(String),
}

/// A missing acknowledgement can mean the guest is already applying the update.
pub(super) async fn start_once(session: &Session, args: &[&str]) -> Result<Option<u64>> {
    session.verify_guest().await?;
    let mut argv = vec![
        "guest",
        "exec",
        &session.vmid,
        "--synchronous",
        "0",
        "--",
        "/usr/bin/ha",
    ];
    argv.extend_from_slice(args);
    argv.extend(["--raw-json", "--no-progress"]);
    Ok(session
        .qm(&argv)
        .await
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .and_then(|v| v["pid"].as_u64())
        .filter(|p| *p > 0))
}
pub(super) async fn rejected(session: &Session, pid: u64) -> Result<bool> {
    session.verify_guest().await?;
    let status: Value = serde_json::from_str(
        &session
            .qm(&["guest", "exec-status", &session.vmid, &pid.to_string()])
            .await?,
    )?;
    Ok(nonempty(&status["exited"])
        && status["exitcode"].as_i64().is_some_and(|n| n != 0)
        && !nonempty(&status["out-truncated"])
        && status["out-data"]
            .as_str()
            .and_then(|s| serde_json::from_str::<Value>(s).ok())
            .is_some_and(|v| v["result"] == "error"))
}
fn restart_changes(before: &Value, after: &Value) -> Option<Value> {
    if before["bootId"].as_str()? != after["bootId"].as_str()?
        || before["fleet"]["evidence"] != "measured"
        || after["fleet"]["evidence"] != "measured"
    {
        return None;
    }
    let previous = before["fleet"]["services"].as_array()?;
    let services = after["fleet"]["services"]
        .as_array()?
        .iter()
        .filter(|s| {
            s["required"] == true
                && previous
                    .iter()
                    .any(|p| p["unit"] == s["unit"] && p["required"] == false)
        })
        .map(|s| json!({"unit":s["unit"],"invocationId":s["invocationId"]}))
        .collect::<Vec<_>>();
    Some(json!({"bootId":after["bootId"],"services":services}))
}
pub async fn apply(req: Request) -> Result<Value> {
    if let Some(preview) = &req.preview
        && (req.mode != Mode::Manual
            || !super::programs::known(&req.item)
            || !preview.matches(&req.available)
            || !preview.newer_than(&req.installed))
    {
        return Err("ha_program_candidate_changed".into());
    }
    if req.item == "ha:card:bubble-card" {
        if req.mode == Mode::Latest {
            return Err("ha_candidate_changed".into());
        }
        let session = Session::new(req.guest, Duration::from_secs(90))?;
        session.verify_guest().await?;
        return super::card::install(
            &session,
            &req.installed,
            &req.available,
            req.checksum.as_deref().ok_or("missing_card_checksum")?,
            req.mode == Mode::Automatic,
        )
        .await;
    }
    if req.item == super::app::ID {
        if req.mode == Mode::Latest {
            return Err("ha_candidate_changed".into());
        }
        return super::app::install(
            req.guest,
            &req.installed,
            &req.available,
            req.checksum.as_deref().ok_or("missing_app_checksum")?,
            req.mode == Mode::Automatic,
        )
        .await;
    }
    if super::programs::known(&req.item) {
        if req.mode == Mode::Latest {
            return Err("ha_candidate_changed".into());
        }
        let session = Session::new(req.guest, Duration::from_secs(150))?;
        session.verify_guest().await?;
        return super::programs::install(
            &session,
            &req.item,
            &req.installed,
            &req.available,
            req.checksum.as_deref().ok_or("missing_program_checksum")?,
            req.preview.as_ref(),
            req.mode == Mode::Automatic,
        )
        .await;
    }
    if req.checksum.is_some() {
        return Err("unexpected_checksum".into());
    }
    let component = Component::new(&req.item)?;
    if !valid_version(&req.installed)
        || !valid_version(&req.available)
        || req.installed == req.available
        || component.latest() != (req.mode == Mode::Latest)
        || component.section == "os" && req.mode != Mode::Manual
        || req
            .tls_server_name
            .as_deref()
            .is_some_and(|s| !valid_hostname(s))
    {
        return Err("ha_candidate_changed".into());
    }
    let deadline = Instant::now() + Duration::from_secs(23 * 60);
    let session = || {
        Session::new(
            req.guest.clone(),
            deadline
                .saturating_duration_since(Instant::now())
                .min(Duration::from_secs(35)),
        )
    };
    let before = maintenance::report(&session()?, None)
        .await
        .unwrap_or_default();
    let initial = component.initial(&session()?, &req).await?;
    let mut args = component.args("update");
    if !component.latest() {
        args.extend(["--version", &req.available]);
    }
    let mut pid = start_once(&session()?, &args).await?;
    let mut reboot_sent = false;
    while Instant::now() < deadline {
        match component.observe(&session()?, &req, &initial).await {
            Ok(Observation::Installed(installed)) => {
                let after = maintenance::report(&session()?, None)
                    .await
                    .unwrap_or_default();
                let health = if component.addon.is_some() && initial == "stopped" {
                    "preserved-stopped"
                } else {
                    "passed"
                };
                let mut receipt = json!({"installed":installed,"health":health,"rebootRequired":after["rebootRequired"]});
                if component.section != "os" {
                    receipt["restartChanges"] = json!(restart_changes(&before, &after));
                }
                return Ok(receipt);
            }
            Ok(Observation::RebootPending) if !reboot_sent => {
                // Set only after verifying the guest. Dispatch itself consumes the intent even if its reply is lost.
                if let Ok(result) = start_once(&session()?, &["host", "reboot"]).await {
                    reboot_sent = true;
                    pid = result;
                }
            }
            Ok(_)
                if let Some(id) = pid
                    && rejected(&session()?, id).await.unwrap_or(false) =>
            {
                return Err("ha_update_rejected".into());
            }
            _ => (),
        }
        sleep_until(deadline.min(Instant::now() + Duration::from_secs(6))).await;
    }
    Err("ha_update_unverified".into())
}
