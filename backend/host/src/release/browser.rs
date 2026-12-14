use super::*;
use std::collections::HashSet;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Code<'a> {
    kind: &'a str,
    owner: &'a str,
    host_id: &'a str,
    image_id: &'a str,
    egress: Value,
    #[serde(rename = "releasePreviousBinding", default)]
    _previous: Option<Value>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Slot {
    network_id: String,
    proxy_id: String,
    proxy_image_id: String,
    network: Option<String>,
}

pub(super) struct Binding {
    service: String,
    network_id: String,
    mode: Option<String>,
}

pub(super) fn bindings(
    target: &Recipe,
    browser: &Value,
    code: Option<&Value>,
    observed: &Value,
) -> Result<Vec<Binding>> {
    if !browser["imageId"].as_str().is_some_and(image_id) {
        return Err("browser_configuration".into());
    }
    let mut slots = match browser.get("networks") {
        None => vec![],
        Some(v) => v
            .as_array()
            .filter(|a| (1..=6).contains(&a.len()))
            .ok_or("browser_configuration")?
            .clone(),
    };
    if let Some(v) = code {
        let c = Code::deserialize(v)?;
        let uuid = c.host_id.as_bytes();
        if c.kind != "main"
            || !(1..=320).contains(&c.owner.chars().count())
            || browser["hostId"] != c.host_id
            || !image_id(c.image_id)
            || uuid.len() != 36
            || !uuid.iter().enumerate().all(|(i, &b)| {
                if matches!(i, 8 | 13 | 18 | 23) {
                    b == b'-'
                } else {
                    b.is_ascii_digit() || (b'a'..=b'f').contains(&b)
                }
            })
            || !c.egress.is_object()
            || c.egress.get("network").is_some()
        {
            return Err("code_configuration".into());
        }
        slots.push(c.egress);
    }
    if slots.is_empty() {
        return if target.browser_proxy_units.is_empty() {
            Ok(vec![])
        } else {
            Err("browser_proxy_units".into())
        };
    }
    let units: HashSet<_> = target.browser_proxy_units.iter().collect();
    if units.is_empty()
        || units.len() != target.browser_proxy_units.len()
        || units.len() >= target.units.len()
        || !units.iter().all(|u| target.units.contains(u))
    {
        return Err("browser_proxy_units".into());
    }
    let proxies: Vec<_> = target
        .services
        .iter()
        .filter(|s| s.app == "mira-browser-proxy")
        .collect();
    if proxies.len() != slots.len() {
        return Err("browser_proxy_mapping".into());
    }
    let mut networks = HashSet::new();
    let mut services = HashSet::new();
    let mut bindings = Vec::new();
    for raw in slots {
        if raw
            .get("network")
            .is_some_and(|v| !matches!(v.as_str(), Some("connected" | "internet")))
        {
            return Err("browser_configuration".into());
        }
        let slot: Slot = serde_json::from_value(raw)?;
        if !hex(&slot.network_id, 64)
            || !hex(&slot.proxy_id, 64)
            || !image_id(&slot.proxy_image_id)
            || !matches!(
                slot.network.as_deref(),
                None | Some("connected" | "internet")
            )
        {
            return Err("browser_configuration".into());
        }
        let mut matches = proxies.iter().filter(|s| {
            observed[&s.name]["id"] == slot.proxy_id
                && observed[&s.name]["imageId"] == slot.proxy_image_id
        });
        let name = &matches.next().ok_or("browser_proxy_mapping")?.name;
        if matches.next().is_some()
            || !networks.insert(slot.network_id.clone())
            || !services.insert(name)
        {
            return Err("browser_proxy_mapping".into());
        }
        bindings.push(Binding {
            service: name.clone(),
            network_id: slot.network_id,
            mode: slot.network,
        });
    }
    Ok(bindings)
}

fn valid_proxy_command(mode: Option<&str>, cmd: &[Value]) -> bool {
    let Some(mode) = mode else {
        return cmd.is_empty();
    };
    if cmd.first().and_then(Value::as_str) != Some(mode) {
        return false;
    }
    match (mode, cmd.len()) {
        ("internet" | "connected", 4) => true,
        ("connected", 5) => cmd[4]
            .as_str()
            .is_some_and(|ip| ip.is_empty() || ip.parse::<std::net::Ipv4Addr>().is_ok()),
        _ => false,
    }
}

/// A normal release reuses the approved networks. Refuse a changed attachment
/// or mode before stopping services, while the installed proxies still work.
/// Docker inspection remains authoritative for the live IDs after replacement.
pub(super) fn check_candidate(
    bindings: &[Binding],
    installed: &Value,
    desired: &Value,
) -> Result<()> {
    const INVALID: &str = "browser_proxy_mapping";
    for binding in bindings {
        let service = &desired["services"][&binding.service];
        let links = service["networks"].as_object().ok_or(INVALID)?;
        let command = match &service["command"] {
            Value::Array(cmd) => cmd.as_slice(),
            Value::Null => &[],
            _ => return Err(INVALID.into()),
        };
        if !valid_proxy_command(binding.mode.as_deref(), command)
            || links.len() != 2
            || installed["services"][&binding.service]["networks"] != service["networks"]
            || links.keys().any(|name| {
                desired["networks"][name].is_null()
                    || desired["networks"][name] != installed["networks"][name]
            })
        {
            return Err(INVALID.into());
        }
    }
    Ok(())
}

pub(super) async fn inspect_slots(
    recipe: &Recipe,
    bindings: &[Binding],
    observed: &Value,
    preflight: bool,
) -> Result<Vec<Value>> {
    const INVALID: &str = "browser_proxy_verification";
    let mut slots = Vec::with_capacity(bindings.len());
    for binding in bindings {
        let proxy = &observed[&binding.service];
        let id = proxy["id"].as_str().ok_or(INVALID)?;
        let network = recipe
            .docker_object(&["network", "inspect", &binding.network_id])
            .await?;
        let data = recipe.docker_object(&["inspect", id]).await?;
        let peers = match &network["Containers"] {
            Value::Object(peers) => Some(peers),
            Value::Null => None,
            _ => return Err(INVALID.into()),
        };
        if network["Id"] != binding.network_id
            || network["Driver"] != "bridge"
            || network["Internal"] != true
            || network["EnableIPv6"] != false
            || network["Options"]["com.docker.network.bridge.gateway_mode_ipv4"]
                != "isolated"
            || peers.is_some_and(|p| p.keys().any(|peer| peer != id))
            || data["Id"] != id
            || data["Image"] != proxy["imageId"]
        {
            return Err(INVALID.into());
        }
        if preflight && proxy["running"] == false && peers.is_none_or(Map::is_empty) {
            continue;
        }
        let endpoints = data["NetworkSettings"]["Networks"]
            .as_object()
            .ok_or(INVALID)?;
        let endpoint = endpoints
            .values()
            .find(|e| e["NetworkID"] == binding.network_id)
            .ok_or(INVALID)?;
        let cmd = match &data["Config"]["Cmd"] {
            Value::Array(cmd) => cmd.as_slice(),
            Value::Null => &[],
            _ => return Err(INVALID.into()),
        };
        if !peers.is_some_and(|p| p.contains_key(id))
            || proxy["running"] != true
            || (!preflight && proxy["health"] != "healthy")
            || endpoints.len() != 2
            || !endpoint["Aliases"]
                .as_array()
                .is_some_and(|a| a.iter().any(|s| s == "mira-egress"))
            || endpoint["DriverOpts"]["com.docker.network.endpoint.ifname"] != "browser"
            || !valid_proxy_command(binding.mode.as_deref(), cmd)
        {
            return Err(INVALID.into());
        }
        let mut slot = json!({"networkId":binding.network_id,"proxyId":id,"proxyImageId":proxy["imageId"]});
        if let Some(mode) = &binding.mode {
            slot["network"] = mode.clone().into();
        }
        slots.push(slot);
    }
    Ok(slots)
}
