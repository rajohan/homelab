use crate::{Result, apt, command};
use chrono::{SecondsFormat, Utc};
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet},
    fs,
    io::{self, Read},
    path::{Component, Path},
    sync::OnceLock,
};

/// What each host reports, by host name.
const HOSTS: &str = include_str!("../../../apps/dashboard/config/host-inventory.json");
/// The runtimes installed on this host. An update of one records its new executable here.
const RUNTIMES: &str = "/etc/homelab-updates/inventory.json";
macro_rules! re {
    ($p:literal) => {{
        static RE: OnceLock<Regex> = OnceLock::new();
        RE.get_or_init(|| Regex::new($p).unwrap())
    }};
}
#[derive(Deserialize, Default, serde::Serialize)]
#[serde(default, rename_all = "camelCase")]
pub(crate) struct Config {
    apt: Option<bool>,
    #[serde(skip)]
    executables: HashMap<String, String>,
    native_applications: Vec<Native>,
    docker_projects: Vec<String>,
    image_tracking_tags: HashMap<String, String>,
}
#[derive(Deserialize, serde::Serialize)]
struct Native {
    provider: String,
    path: String,
    id: Option<String>,
    name: Option<String>,
    /// Software an operator installs when they turn its feature on. Until then the host
    /// reports nothing for it, and its absence is no gap in the report.
    #[serde(default)]
    optional: bool,
}

fn read(path: &Path) -> Result<String> {
    if !path.is_absolute() || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Err("Invalid inventory path".into());
    }
    let f = fs::File::open(path)?;
    if !f.metadata()?.is_file() {
        return Err("Expected an inventory file".into());
    }
    let mut text = String::new();
    f.take(1_000_001).read_to_string(&mut text)?;
    if text.len() > 1_000_000 {
        return Err("Inventory file exceeded its limit".into());
    }
    Ok(text)
}
#[derive(Deserialize)]
struct Runtimes {
    #[serde(default)]
    executables: HashMap<String, String>,
}
/// The packaged inventory, before applying machine-local runtime paths.
pub(crate) fn registered(host: &str) -> Result<Config> {
    serde_json::from_str::<HashMap<String, Config>>(HOSTS)?
        .remove(host)
        .ok_or_else(|| "Unregistered inventory host".into())
}

fn config(host: &str) -> Result<Config> {
    let mut cfg = registered(host)?;
    let path = Path::new(RUNTIMES);
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(cfg),
        other => other?,
    };
    #[cfg(unix)]
    for parent in path.ancestors() {
        use std::os::unix::fs::MetadataExt;
        let st = fs::symlink_metadata(parent)?;
        if st.uid() != 0 || st.mode() & 0o022 != 0 || st.file_type().is_symlink() {
            return Err("Untrusted host inventory configuration".into());
        }
    }
    cfg.executables = serde_json::from_str::<Runtimes>(&read(path)?)?.executables;
    Ok(cfg)
}
#[cfg(target_os = "linux")]
pub(crate) fn github_cli() -> Result<String> {
    config("main")?
        .executables
        .remove("github-cli")
        .ok_or_else(|| "No managed GitHub CLI on Main".into())
}

fn scoped_id(s: &str) -> bool {
    re!(r"^[a-z0-9][a-z0-9_.-]{0,79}$").is_match(s)
}
fn provider(p: &str) -> Option<(&'static str, &'static [&'static str])> {
    Some(match p {
        "adguard-home" => ("AdGuard Home", &["--version"]),
        "adguardhome-sync" => ("AdGuard Home Sync", &["--version"]),
        "node-exporter" => ("Node Exporter", &["--version"]),
        "smartctl-exporter" => ("SMART Exporter", &["--version"]),
        "blackbox-exporter" => ("Blackbox Exporter", &["--version"]),
        "alertmanager" => ("Alertmanager", &["--version"]),
        "victoriametrics" => ("VictoriaMetrics", &["-version"]),
        "prometheus" => ("Prometheus", &["--version"]),
        "alloy" => ("Grafana Alloy", &["--version"]),
        "loki" => ("Grafana Loki", &["-version"]),
        "traefik" => ("Traefik", &["version"]),
        "crowdsec" => ("CrowdSec", &["-version"]),
        "nut" => ("Network UPS Tools", &["-V"]),
        _ => return None,
    })
}
async fn native_version(entry: &Native) -> Result<String> {
    let path = Path::new(&entry.path);
    if !path.is_absolute() || path.components().any(|p| matches!(p, Component::ParentDir))
    {
        return Err("Invalid native application path".into());
    }
    if let Some((_, args)) = provider(&entry.provider) {
        // cscli has a version command where CrowdSec itself has a flag.
        let args: &[&str] = if entry.id.as_deref() == Some("cscli") {
            &["version"]
        } else {
            args
        };
        let (status, out) = command::capture(&entry.path, args, true).await?;
        if !status.success() {
            return Err("Application version check failed".into());
        }
        return re!(
            r"(?:^|[^0-9])v?([0-9]+\.[0-9]+\.[0-9]+(?:-(?:alpha|beta|rc)[A-Za-z0-9.-]*)?)"
        )
        .captures(&out)
        .map(|m| m[1].to_owned())
        .ok_or_else(|| "Unknown application version".into());
    }
    if entry.provider == "pve-exporter" {
        return crate::native::exporter_environment(path);
    }
    let text = read(path)?;
    let version = match entry.provider.as_str() {
        "nextcloud" => {
            re!(r#"\$OC_VersionString\s*=\s*['"]([0-9]+\.[0-9]+\.[0-9]+)['"]"#)
                .captures(&text)
                .map(|m| m[1].to_owned())
        }
        // Running code-server writes a default configuration into the caller's home,
        // so its version comes from the package file it ships.
        "code-server" => {
            let package: Value = serde_json::from_str(&text)?;
            (package["name"] == "code-server")
                .then(|| package["version"].as_str())
                .flatten()
                .filter(|v| re!(r"^[0-9]+\.[0-9]+\.[0-9]+$").is_match(v))
                .map(str::to_owned)
        }
        "pgadmin" => {
            if !text.lines().any(|l| {
                l.strip_prefix("Name: ")
                    .is_some_and(|v| v.eq_ignore_ascii_case("pgadmin4"))
            }) {
                return Err("Unexpected Python distribution metadata".into());
            }
            re!(r"(?m)^Version: ([0-9]+\.[0-9]+(?:\.[0-9]+)?)$")
                .captures(&text)
                .map(|m| m[1].to_owned())
        }
        _ => None,
    };
    version.ok_or_else(|| "Unrecognized application metadata".into())
}
fn unknown(
    id: String,
    name: &str,
    kind: &str,
    installed: String,
    release: &str,
) -> Value {
    json!({"id":id,"name":name,"kind":kind,"installed":installed,"available":null,"status":"unknown","release":release})
}
async fn runtimes(cfg: &Config) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    for (name, path) in &cfg.executables {
        if !matches!(name.as_str(), "bun" | "node" | "github-cli") {
            return Err("Unsupported runtime".into());
        }
        let output = command::run(path, ["--version"]).await?;
        let ver = re!(r"(?:^|[^0-9])v?([0-9]+\.[0-9]+\.[0-9]+(?:-[A-Za-z0-9.-]+)?)")
            .captures(output.lines().next().unwrap_or(""))
            .map(|m| m[1].to_owned())
            .unwrap_or_else(|| "Not reported".to_owned());
        items.push(unknown(
            format!("runtime:{name}"),
            name,
            "runtime",
            ver,
            name,
        ));
    }
    Ok(items)
}
async fn native(entries: &[Native]) -> Result<(Vec<Value>, bool)> {
    if entries.len() > 100 {
        return Err("Too many registered native applications".into());
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    let mut complete = true;
    for e in entries {
        let id = e.id.as_deref().unwrap_or(&e.provider);
        let preset = provider(&e.provider);
        if !scoped_id(id)
            || !seen.insert(id)
            || preset.is_none()
                && !matches!(
                    e.provider.as_str(),
                    "pgadmin"
                        | "pve-exporter"
                        | "nextcloud"
                        | "code-server"
                        | "rpi-eeprom"
                        | "nextcloud-app"
                )
        {
            return Err("Invalid native application definition".into());
        }
        let name = e
            .name
            .as_deref()
            .unwrap_or_else(|| preset.map_or(e.provider.as_str(), |(label, _)| label));
        if name.is_empty() || name.encode_utf16().count() > 200 {
            return Err("Invalid native application name".into());
        }
        if e.optional && matches!(Path::new(&e.path).try_exists(), Ok(false)) {
            continue;
        }
        // Nextcloud's apps, each an update of its own. The app store's answer stands the
        // way APT's does.
        if e.provider == "nextcloud-app" {
            match crate::native::nextcloud_apps(Path::new(&e.path)) {
                Ok(apps) => {
                    for crate::native::NextcloudApp {
                        id: app,
                        name,
                        installed,
                        available,
                    } in apps
                    {
                        let mut row = unknown(
                            format!("{}{app}", crate::native::NEXTCLOUD_APP),
                            &name,
                            "application",
                            installed,
                            &e.provider,
                        );
                        row["status"] = if available.is_some() {
                            "available"
                        } else {
                            "current"
                        }
                        .into();
                        row["available"] = available.into();
                        rows.push(row);
                    }
                }
                Err(_) => complete = false,
            }
            continue;
        }
        // The bootloader's candidate is an image its APT package ships, so the host
        // reports it the way it reports APT updates.
        let (version, bootloader) = if e.provider == "rpi-eeprom" {
            match crate::native::bootloader(Path::new(&e.path)).await {
                Ok(found) => (Ok(found.installed.clone()), Some(found)),
                Err(err) => (Err(err), None),
            }
        } else {
            (native_version(e).await, None)
        };
        let mut row = unknown(
            format!("application:{id}"),
            name,
            "application",
            version.as_deref().unwrap_or("Not reported").into(),
            &e.provider,
        );
        complete &= version.is_ok();
        // Nextcloud installs only what its update server offers this installation, and
        // that server rolls a release out gradually. Without an answer the field is left
        // out, and the worker does not count a published release as available.
        if e.provider == "nextcloud"
            && let Ok(installed) = &version
            && let Ok(offered) =
                crate::native::nextcloud_offer(Path::new(&e.path), installed).await
        {
            row["offered"] = json!(offered);
        }
        if let Some(crate::native::Bootloader {
            available, current, ..
        }) = bootloader
        {
            row["available"] = available.into();
            row["status"] = if current { "current" } else { "available" }.into();
        }
        rows.push(row);
    }
    Ok((rows, complete))
}
async fn docker(cfg: &Config) -> Result<Vec<Value>> {
    let mut items = Vec::new();
    for project in &cfg.docker_projects {
        if !scoped_id(project) {
            return Err("Invalid Docker project".into());
        }
        let filter = format!("label=com.docker.compose.project={project}");
        let ids = command::run(
            "/usr/bin/docker",
            ["ps", "-aq", "--no-trunc", "--filter", &filter],
        )
        .await?;
        for id in ids.split_whitespace() {
            if !re!(r"^[a-f0-9]{64}$").is_match(id) || items.len() >= 5000 {
                return Err("Unexpected Docker inventory".into());
            }
            let data = command::run(
                "/usr/bin/docker",
                [
                    "inspect",
                    "--format",
                    "[{{json .Name}},{{json .Config.Image}},{{json .Image}}]",
                    id,
                ],
            )
            .await?;
            let [name, image, installed]: [String; 3] = serde_json::from_str(&data)?;
            let data = command::run(
                "/usr/bin/docker",
                [
                    "image",
                    "inspect",
                    "--format",
                    "[{{json .Os}},{{json .Architecture}},{{json .Variant}}]",
                    &installed,
                ],
            )
            .await?;
            let (os, architecture, variant): (String, String, Option<String>) =
                serde_json::from_str(&data)?;
            let name = name.trim_start_matches('/');
            let mut row = json!({"id":format!("docker:{id}"),"name":name,"kind":"container","installed":installed,"available":null,"status":"unknown","image":image,"held":false,"pinned":image.contains('@'),"platform":{"os":os,"architecture":architecture}});
            if let Some(v) = variant.filter(|v| !v.is_empty()) {
                row["platform"]["variant"] = json!(v);
            }
            if let Some(tag) = cfg.image_tracking_tags.get(name) {
                if !re!(r"^[A-Za-z0-9_][A-Za-z0-9_.-]{0,127}$").is_match(tag) {
                    return Err("Invalid image tracking tag".into());
                }
                row["imageTag"] = json!(tag);
            }
            items.push(row);
        }
    }
    Ok(items)
}
async fn observe(cfg: &Config, with_os: bool) -> Result<Value> {
    let now = Utc::now().to_rfc3339_opts(SecondsFormat::Micros, true);
    let reboot = match fs::metadata("/var/run/reboot-required") {
        Ok(_) => Some(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Some(false),
        _ => None,
    };
    let mut items = Vec::new();
    let mut kinds = Vec::new();
    let mut complete = true;
    let mut metadata = None;
    if with_os && cfg.apt.unwrap_or(true) {
        kinds.push("os");
        match apt::observe().await {
            Ok(packages) => {
                metadata = packages.repository_metadata_at;
                items.extend(packages.items.into_iter().map(|p| json!(p)));
            }
            Err(_) => complete = false,
        }
    }
    if !cfg.executables.is_empty() {
        kinds.push("runtime");
    }
    if !cfg.native_applications.is_empty() {
        kinds.push("application");
    }
    match runtimes(cfg).await {
        Ok(rows) => items.extend(rows),
        Err(_) => complete = false,
    }
    match native(&cfg.native_applications).await {
        Ok((rows, ok)) => {
            items.extend(rows);
            complete &= ok;
        }
        Err(_) => complete = false,
    }
    if !cfg.docker_projects.is_empty() {
        kinds.push("container");
        match docker(cfg).await {
            Ok(rows) => items.extend(rows),
            Err(_) => complete = false,
        }
    }
    if kinds.is_empty() {
        if !with_os {
            return Ok(json!({"empty":true}));
        }
        return Err("No inventory sources are configured".into());
    }
    // A host with an inventory also reports the host tool itself, so it can be updated.
    if !kinds.contains(&"application") {
        kinds.push("application");
    }
    items.push(unknown(
        "application:homelab-host".into(),
        "Homelab host tool",
        "application",
        env!("CARGO_PKG_VERSION").into(),
        "homelab-host",
    ));
    if items.len() > 5000 {
        return Err("Inventory exceeds its item limit".into());
    }
    Ok(
        json!({"capturedAt":now,"rebootRequired":reboot,"rebootObservedAt":now,"repositoryMetadataAt":metadata,"complete":complete,"coveredKinds":kinds,"items":items}),
    )
}
pub async fn collect() -> Result<Value> {
    observe(&config(&crate::short_hostname()?)?, true).await
}

/// Fail before looking up a publisher credential or trusting an enabled timer.
pub(crate) fn check_source(source: &str) -> Result<()> {
    if !re!(r"^[a-z0-9][a-z0-9_-]{0,99}$").is_match(source)
        || source != crate::short_hostname()?
    {
        return Err("invalid_update_source".into());
    }
    Ok(())
}

pub async fn configured_software(source: &str) -> Result<Value> {
    check_source(source)?;
    let timer = format!(
        "/etc/systemd/system/timers.target.wants/homelab-update-inventory@{source}.timer"
    );
    match fs::symlink_metadata(timer) {
        Ok(st) if st.file_type().is_symlink() => observe(&config(source)?, false).await,
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e.into()),
        _ => Ok(Value::Null),
    }
}
