use super::{Guest, Session, valid_slug};
use crate::{Result, digest::bytes_hash};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use uuid::Uuid;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    guest: Guest,
    unit: Option<String>,
}

#[derive(Deserialize)]
struct Repair {
    #[serde(rename = "type")]
    kind: String,
    context: String,
    reference: Option<Value>,
}
#[derive(Deserialize)]
struct Repairs {
    issues: Vec<Repair>,
    suggestions: Vec<Repair>,
    checks: Vec<serde_json::Map<String, Value>>,
}
impl Repairs {
    fn requirements(self, pending: bool) -> (Option<bool>, HashSet<String>) {
        let os_reboot = pending
            || self.issues.iter().any(|r| {
                matches!(r.context.as_str(), "system" | "os")
                    && r.kind == "reboot_required"
            })
            || self.suggestions.iter().any(|r| {
                matches!(r.context.as_str(), "system" | "os")
                    && r.kind == "execute_reboot"
            });
        let checked = self.checks.iter().any(|c| {
            c.get("slug").and_then(Value::as_str) == Some("reboot_required")
                && c.get("enabled").and_then(Value::as_bool) == Some(true)
        });
        let services = self
            .suggestions
            .into_iter()
            .filter(|r| r.kind == "execute_restart")
            .filter_map(|r| match r.context.as_str() {
                "core" | "supervisor"
                    if r.reference
                        .as_ref()
                        .is_none_or(|v| v.is_null() || v.as_str() == Some("")) =>
                {
                    Some(format!("ha:{}", r.context))
                }
                "addon" | "app" => r
                    .reference
                    .as_ref()?
                    .as_str()
                    .filter(|s| valid_slug(s))
                    .map(|s| format!("ha:addon:{s}")),
                _ => None,
            })
            .collect();
        ((os_reboot || checked).then_some(os_reboot), services)
    }
}
fn core_sample(output: &str, boot: Uuid, now: f64) -> Option<bool> {
    if output.len() > 4096 {
        return None;
    }
    let text = output.trim_start();
    let mut values = serde_json::Deserializer::from_str(text).into_iter::<Value>();
    let sample = values.next()?.ok()?;
    let process = text[values.byte_offset()..].trim().strip_prefix("1 (")?;
    let start = process.rsplit_once(')')?.1.split_whitespace().nth(19)?;
    if !start.bytes().all(|b| b.is_ascii_digit())
        || sample["instance"].as_str()? != format!("{boot}:{start}")
        || !(0.0..=150.0).contains(&(now - sample["observedAt"].as_f64()?))
    {
        return None;
    }
    sample["required"].as_bool()
}

struct Component {
    unit: String,
    label: String,
    names: Vec<String>,
    state: Option<String>,
}
fn components(info: &Value) -> Result<Vec<Component>> {
    let mut components = vec![
        Component {
            unit: "ha:core".into(),
            label: "Home Assistant Core".into(),
            names: vec!["homeassistant".into()],
            state: None,
        },
        Component {
            unit: "ha:supervisor".into(),
            label: "Home Assistant Supervisor".into(),
            names: vec!["hassio_supervisor".into()],
            state: None,
        },
    ];
    let mut slugs = HashSet::new();
    for a in info["addons"]
        .as_array()
        .filter(|r| r.len() <= 512)
        .ok_or("incomplete_ha_components")?
    {
        let slug = a["slug"]
            .as_str()
            .filter(|s| valid_slug(s))
            .ok_or("invalid_ha_addon")?;
        let name = a["name"]
            .as_str()
            .filter(|s| {
                !s.trim().is_empty()
                    && s.chars().count() <= 160
                    && !s.chars().any(char::is_control)
            })
            .ok_or("invalid_ha_addon")?;
        let state = a["state"].as_str().ok_or("invalid_ha_addon")?;
        if !slugs.insert(slug) {
            return Err("duplicate_ha_addon".into());
        }
        components.push(Component {
            unit: format!("ha:addon:{slug}"),
            label: name.into(),
            names: vec![format!("app_{slug}"), format!("addon_{slug}")],
            state: Some(state.into()),
        });
    }
    Ok(components)
}

struct Instance {
    invocation: Option<String>,
    healthy: bool,
}
async fn instances(
    session: &Session,
    components: &[Component],
) -> Result<HashMap<String, Instance>> {
    let output = session
        .guest(&["/usr/bin/docker", "ps", "--all", "--format", "{{.Names}}"])
        .await?;
    let observed: HashSet<_> = output.lines().collect();
    let selected: HashSet<_> = components
        .iter()
        .flat_map(|c| c.names.iter().map(String::as_str))
        .filter(|s| observed.contains(s))
        .collect();
    let mut rows = HashMap::new();
    if selected.is_empty() {
        return Ok(rows);
    }
    let mut args = vec![
        "/usr/bin/docker",
        "inspect",
        "--format",
        "{{.Name}}|{{.ID}}|{{.State.Running}}|{{.State.StartedAt}}|{{if .State.Health}}{{.State.Health.Status}}{{end}}",
    ];
    args.extend(selected.iter().copied());
    for line in session.guest(&args).await?.lines() {
        let data: Vec<_> = line.split('|').collect();
        let [raw, id, running, started, health] = data.as_slice() else {
            return Err("invalid_ha_instance".into());
        };
        let name = raw.trim_start_matches('/');
        if !selected.contains(name)
            || id.len() != 64
            || !id
                .bytes()
                .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            || started.is_empty()
            || !matches!(*running, "true" | "false")
        {
            return Err("invalid_ha_instance".into());
        }
        let invocation = (*running == "true")
            .then(|| bytes_hash(format!("{id}|{started}").as_bytes())[..32].to_owned());
        if rows
            .insert(
                name.to_owned(),
                Instance {
                    invocation,
                    healthy: matches!(*health, "" | "healthy"),
                },
            )
            .is_some()
        {
            return Err("duplicate_ha_instance".into());
        }
    }
    if rows.len() != selected.len() {
        return Err("incomplete_ha_instances".into());
    }
    Ok(rows)
}

pub(crate) async fn report(session: &Session, unit: Option<&str>) -> Result<Value> {
    session.verify_guest().await?;
    let boot_command = ["/bin/cat", "/proc/sys/kernel/random/boot_id"];
    let boot = Uuid::parse_str(session.guest(&boot_command).await?.trim())?;
    if boot.is_nil() {
        return Err("invalid_guest_boot".into());
    }
    let supervisor = session.cli(&["supervisor", "info"]).await?;
    let repairs: Repairs =
        serde_json::from_value(session.cli(&["resolution", "info"]).await?)?;
    let os = session.cli(&["os", "info"]).await?;
    let pending = os["version_pending"]
        .as_str()
        .is_some_and(|s| !s.is_empty() && Some(s) != os["version"].as_str());
    let (reboot, requested) = repairs.requirements(pending);
    let components = components(&supervisor)?;
    let instances = instances(session, &components).await?;
    let mut services = Vec::new();
    for c in components {
        let mut found = c.names.iter().filter_map(|s| instances.get(s));
        let one = found.next().filter(|_| found.next().is_none());
        let invocation = one.and_then(|i| i.invocation.as_deref());
        let running = invocation.is_some();
        let active = if running {
            Some("active")
        } else if one.is_some() || c.state.as_deref() == Some("stopped") {
            Some("inactive")
        } else {
            None
        };
        let required = if requested.contains(&c.unit) {
            Some(true)
        } else if c.unit == "ha:core" {
            if running {
                let raw = session
                    .container(&[
                        "/bin/cat",
                        "/run/homelab-core-restart.json",
                        "/proc/1/stat",
                    ])
                    .await
                    .ok();
                raw.as_deref().and_then(|s| {
                    core_sample(
                        s,
                        boot,
                        SystemTime::now()
                            .duration_since(UNIX_EPOCH)
                            .ok()?
                            .as_secs_f64(),
                    )
                })
            } else {
                None
            }
        } else {
            Some(false)
        };
        let healthy = running
            && one.is_some_and(|i| i.healthy)
            && c.state.as_ref().is_none_or(|s| s == "started");
        services.push(json!({"unit":c.unit,"label":c.label,"invocationId":invocation,"active":active,"restartable":running,"required":required,"healthy":healthy}));
    }
    if session.guest(&boot_command).await?.trim() != boot.to_string() {
        return Err("guest_boot_changed".into());
    }
    let mut result = json!({"bootId":boot,"active":null,"invocationId":null,"rebootRequired":reboot,"serviceRestartRequired":null,"health":supervisor["healthy"]==true});
    if let Some(unit) = unit {
        let s = services
            .iter()
            .find(|s| s["unit"] == unit)
            .ok_or("unknown_ha_service")?;
        result["active"] = s["active"].clone();
        result["invocationId"] = s["invocationId"].clone();
        result["canonicalUnit"] = unit.into();
        result["serviceEvidence"] = "measured".into();
        result["serviceRestartRequired"] = s["required"].clone();
        result["health"] = json!(
            s["healthy"] == true && (unit != "ha:supervisor" || result["health"] == true)
        );
    }
    result["fleet"] = json!({"evidence":"measured","services":services});
    Ok(result)
}

pub async fn inspect(req: Request) -> Result<Value> {
    let session = Session::new(req.guest, Duration::from_secs(33))?;
    report(&session, req.unit.as_deref()).await
}
