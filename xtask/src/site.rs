//! Check Main's declared browser capacity against the files shipped with it.
//! Read only repository inputs. Live network and container IDs stay on the host.
use serde_json::{Value, json};
use std::{collections::BTreeSet, error::Error, fs};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
const PROXY: &str = "mira-browser-proxy-";
const HOST: &str = "mira-browser-host";
const UNITS: &str = "backend/host/files/all/etc/systemd/system";

fn names(list: &Value) -> Result<BTreeSet<&str>> {
    let rows = list.as_array().ok_or("Expected a service list.")?;
    let names = rows
        .iter()
        .filter_map(Value::as_str)
        .collect::<BTreeSet<_>>();
    if names.len() != rows.len() {
        return Err("Duplicate or invalid service name.".into());
    }
    Ok(names)
}

fn proxies(services: &Value) -> BTreeSet<&str> {
    services
        .as_object()
        .into_iter()
        .flatten()
        .map(|(name, _)| name.as_str())
        .filter(|s| s.starts_with(PROXY))
        .collect()
}

/// Each isolated network must belong to its one proxy in the static project.
/// Containers started later by the browser host are checked separately.
fn isolated_links(project: &Value, browser: &BTreeSet<&str>) -> bool {
    let Some(networks) = project["networks"].as_object() else {
        return false;
    };
    let Some(services) = project["services"].as_object() else {
        return false;
    };
    for name in networks.keys() {
        let proxy = match name.as_str() {
            "mira-code" => "mira-code-proxy".to_owned(),
            "mira-browser-outbound" | "mira-browser-connected-outbound" => continue,
            _ => {
                let Some(slot) = name.strip_prefix("mira-browser-") else {
                    continue;
                };
                let proxy = format!("{PROXY}{slot}");
                if !browser.contains(proxy.as_str()) {
                    return false;
                }
                proxy
            }
        };
        let mut peers = services
            .iter()
            .filter(|(_, service)| match &service["networks"] {
                Value::Object(links) => links.contains_key(name),
                Value::Array(links) => links.iter().any(|link| link == name),
                _ => false,
            })
            .map(|(name, _)| name);
        if peers.next() != Some(&proxy) || peers.next().is_some() {
            return false;
        }
    }
    true
}

fn compose(path: &str) -> Result<Value> {
    let text = fs::read_to_string(path)?;
    serde_saphyr::from_str(&text)
        .map_err(|err| format!("Cannot read {path}: {err}").into())
}

/// Detect partial capacity changes before a release starts replacing containers.
pub(super) fn check() -> Result<()> {
    let site = compose("deploy/sites/main/compose.yaml")?;
    let base = compose("deploy/compose.browser.yaml")?;
    let overlay = compose("deploy/compose.browser-network.yaml")?;
    let services = &site["services"];
    let browser = proxies(services);
    if !(1..=6).contains(&browser.len())
        || proxies(&base["services"]) != browser
        || proxies(&overlay["services"]) != browser
        || proxies(&services[HOST]["depends_on"]) != browser
        || proxies(&base["services"][HOST]["depends_on"]) != browser
    {
        return Err(
            "Main, browser overlays and browser host dependencies disagree on the slots."
                .into(),
        );
    }

    if !isolated_links(&site, &browser) || !isolated_links(&base, &browser) {
        return Err("Check isolated network ownership and orphaned slots.".into());
    }
    let recipes: Vec<Value> = serde_json::from_str(
        site["x-deployment-targets"]
            .as_str()
            .ok_or("Missing deployment targets.")?,
    )?;
    let recipe = recipes
        .iter()
        .find(|r| r["id"] == "main")
        .ok_or("Missing Main recipe.")?;
    let units = names(&recipe["units"])?;
    let proxy_units = names(&recipe["browserProxyUnits"])?;
    let declared = recipe["services"]
        .as_array()
        .ok_or("Missing release services.")?;
    let health: Value = serde_json::from_str(&fs::read_to_string(
        "backend/host/files/main/etc/homelab/app-health.json",
    )?)?;
    let project = health["projects"]
        .as_array()
        .and_then(|p| p.iter().find(|p| p["project"] == site["name"]))
        .ok_or("Missing Main health project.")?;
    let monitored = names(&project["services"])?;
    let ordering = fs::read_to_string(format!("{UNITS}/homelab-{HOST}.service"))?;
    let after: BTreeSet<_> = ordering
        .lines()
        .filter_map(|s| s.strip_prefix("After="))
        .flat_map(str::split_whitespace)
        .collect();
    let catalog: Vec<Value> = serde_json::from_str(&fs::read_to_string(
        "apps/dashboard/config/maintenance-targets.homelab.json",
    )?)?;
    let ids: BTreeSet<_> = catalog.iter().filter_map(|r| r["id"].as_str()).collect();
    let grants: Value = serde_json::from_str(
        site["x-maintenance-targets"]
            .as_str()
            .ok_or("Missing Main restart grants.")?,
    )?;
    if ids.len() != catalog.len() || !names(&grants)?.is_subset(&ids) {
        return Err("Invalid or duplicate maintenance target in Main.".into());
    }
    for service in ["dashboard", "worker"] {
        let env = &services[service]["environment"];
        if env["HOMELAB_DASHBOARD_MAINTENANCE_PROFILE"] != "homelab"
            || env["HOMELAB_DASHBOARD_MAINTENANCE_TARGETS"]
                != site["x-maintenance-targets"]
            || env["HOMELAB_DASHBOARD_DEPLOYMENT_TARGETS"] != site["x-deployment-targets"]
        {
            return Err(format!("{service} does not use Main's reviewed deployment and maintenance targets.").into());
        }
    }
    let count = browser.len() + 1;
    if proxy_units.len() != count
        || declared
            .iter()
            .filter(|s| s["app"] == "mira-browser-proxy")
            .count()
            != count
    {
        return Err(
            "Release must include one proxy per browser slot and one for code.".into(),
        );
    }
    for name in browser.iter().copied().chain(["mira-code-proxy"]) {
        let unit = format!("homelab-{name}.service");
        let body = fs::read_to_string(format!("{UNITS}/{unit}"))?;
        let id = format!("main-{name}");
        if !proxy_units.contains(unit.as_str())
            || !units.contains(unit.as_str())
            || !after.contains(unit.as_str())
            || !monitored.contains(name)
            || !body.lines().any(|l| {
                l.starts_with("ExecStart=") && l.ends_with(&format!(" {name} {name}"))
            })
            || !declared
                .iter()
                .any(|s| s["name"] == name && s["app"] == "mira-browser-proxy")
            || !catalog.iter().any(|r| {
                r["id"] == id
                    && r["service"] == unit
                    && r["health"][2] == format!("homelab-dashboard-{name}-1")
            })
        {
            return Err(format!(
                "Check release, systemd, health and maintenance mapping for {name}."
            )
            .into());
        }
        let service = &services[name];
        let network = name
            .replace("-proxy-", "-")
            .trim_end_matches("-proxy")
            .to_owned();
        let attachments = |outbound: &str| {
            json!({
                (&network): {"aliases": ["mira-egress"], "interface_name": "browser"},
                (outbound): {"interface_name": "external", "gw_priority": 1}
            })
        };
        let outbound = if name.starts_with(PROXY) {
            "mira-browser-connected-outbound"
        } else {
            "mira-browser-outbound"
        };
        if service["image"] != "{{image:mira-browser-proxy}}"
            || base["networks"][&network] != site["networks"][&network]
            || site["networks"][&network]["internal"] != true
            || site["networks"][&network]["enable_ipv6"] != false
            || site["networks"][&network]["driver_opts"]["com.docker.network.bridge.gateway_mode_ipv4"]
                != "isolated"
            || base["services"][name]["networks"] != attachments("mira-browser-outbound")
            || service["networks"] != attachments(outbound)
        {
            return Err(
                format!("Check isolated and outbound network links for {name}.").into(),
            );
        }
        if name.starts_with(PROXY) {
            let mode = service["command"][0]
                .as_str()
                .ok_or("Missing browser mode.")?;
            if !matches!(mode, "internet" | "connected")
                || overlay["services"][name]["command"][0] != mode
                || overlay["services"][name]["networks"] != service["networks"]
                || services[HOST]["depends_on"][name]["condition"] != "service_healthy"
            {
                return Err(format!(
                    "Browser mode, network or health dependency differs for {name}."
                )
                .into());
            }
        }
    }
    println!(
        "Verified {} browser slots and the code proxy against Main's release inputs.",
        browser.len()
    );
    Ok(())
}
