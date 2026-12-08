mod archive;
mod binary;
mod download;
mod links;
mod packages;
mod runtime;
use crate::{Result, maintenance::report, software};
use download::Fetch;
use regex::Regex;
use serde::Deserialize;
use serde_json::{Value, json};
use std::{collections::BTreeSet, fs::File, path::Path, sync::LazyLock, time::Duration};

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct Request {
    recipe: String,
    item: String,
    installed: String,
    available: String,
    release: String,
    automatic: bool,
    github_token: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Driver {
    item: String,
    release: String,
    inspect: Option<Vec<String>>,
    install: Option<Vec<String>>,
    recipe: Option<Value>,
    health: Vec<String>,
}
#[derive(PartialEq, Eq, Clone, Copy)]
enum Active {
    Running,
    Stopped,
    NoService,
    Probe,
    Verified,
}

pub(super) fn lock(p: &Path) -> Result<File> {
    if !p.is_absolute() || p.canonicalize()? != p {
        return Err("native_path_changed".into());
    }
    let file = File::open(p)?;
    if !file.metadata()?.is_dir() {
        return Err("invalid_native_directory".into());
    }
    file.try_lock()?;
    Ok(file)
}
fn canonical(path: &str) -> Result<&Path> {
    let p = Path::new(path);
    if p.canonicalize()?.as_path() != p || !p.is_file() {
        return Err("native_path_changed".into());
    }
    Ok(p)
}
/// The registered path of a program: a regular file, or a link to a version beside it.
fn program(path: &str) -> Result<&Path> {
    let p = Path::new(path);
    match links::current(p)? {
        Some(_) => Ok(p),
        None => canonical(path),
    }
}
fn chmod(path: &Path, mode: u32) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))?;
        Ok(())
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Err("native_install_requires_linux".into())
    }
}
fn text<'a>(r: &'a Value, name: &str) -> Result<&'a str> {
    r[name]
        .as_str()
        .ok_or_else(|| "invalid_installer_recipe".into())
}
async fn active(service: Option<&str>) -> Result<Active> {
    let Some(s) = service else {
        return Ok(Active::NoService);
    };
    match software::run(
        "/usr/bin/systemctl",
        &["show", "--property=ActiveState", "--value", s],
        30,
    )
    .await?
    .as_str()
    {
        "active" => Ok(Active::Running),
        "inactive" => Ok(Active::Stopped),
        _ => Err("unstable_native_service".into()),
    }
}
async fn architecture() -> Result<String> {
    match software::run("/usr/bin/uname", &["-m"], 30).await?.as_str() {
        "x86_64" => Ok("amd64".into()),
        "aarch64" => Ok("arm64".into()),
        _ => Err("unsupported_host_architecture".into()),
    }
}
async fn invoke(base: &[String], extra: &[&str], seconds: u64) -> Result<String> {
    let (program, args) = base.split_first().ok_or("invalid_installer_recipe")?;
    let (status, out) = crate::command::capture_with_timeout(
        program,
        args.iter().map(String::as_str).chain(extra.iter().copied()),
        true,
        Duration::from_secs(seconds),
    )
    .await?;
    if !status.success() {
        return Err("native_update_command_failed".into());
    }
    Ok(out.trim_end().into())
}
fn version_output(text: &str) -> Result<String> {
    static VERSION: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"v?([0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9.-]+)?)").unwrap()
    });
    let mut found = BTreeSet::new();
    for cap in VERSION.captures_iter(text) {
        let span = cap.get(0).unwrap();
        if text[..span.start()]
            .bytes()
            .next_back()
            .is_some_and(|c| c.is_ascii_digit() || c == b'.')
            || text[span.end()..]
                .bytes()
                .next()
                .is_some_and(|c| c.is_ascii_alphanumeric() || b".-_".contains(&c))
        {
            continue;
        }
        found.insert(cap[1].to_owned());
    }
    if found.len() != 1 {
        return Err("ambiguous_native_version".into());
    }
    Ok(found.pop_first().unwrap())
}
fn stable(s: &str) -> Result<[u64; 3]> {
    let mut parts = [0u64; 3];
    let mut iter = s.split('.');
    for p in &mut parts {
        let raw = iter
            .next()
            .filter(|x| !x.is_empty() && x.bytes().all(|b| b.is_ascii_digit()))
            .ok_or("invalid_stable_version")?;
        *p = raw.parse()?;
    }
    if iter.next().is_some() {
        return Err("invalid_stable_version".into());
    }
    Ok(parts)
}
/// `homelab-host program-install NAME VERSION`: the first installation of one of this
/// host's registered programs that are a single released file. From then on the Updates
/// page keeps it current.
pub(crate) async fn first_install(name: &str, version: &str) -> Result<()> {
    #[cfg(unix)]
    if !crate::local::root() {
        return Err("Run as root".into());
    }
    let driver: Driver = software::native_program(name)?;
    let recipe = driver.recipe.as_ref();
    let path = recipe.and_then(|recipe| recipe["binary"].as_str());
    let Some(path) = path.filter(|_| name != "homelab-host" && binary::supported(name))
    else {
        return Err("unsupported_native_provider".into());
    };
    stable(version)?;
    binary::first(name, Path::new(path), version, &Fetch::new(None)?).await
}
pub(crate) async fn install(req: Request) -> Result<Value> {
    let driver: Driver = match software::recipe(&req.recipe, "native") {
        Err(_) if req.release == "homelab-host" => software::own_tool()?,
        found => found?,
    };
    let payload = driver.recipe.as_ref();
    if driver.item != req.item
        || driver.release != req.release
        || payload.is_some_and(|r| r["application"] != req.release)
    {
        return Err("native_recipe_changed".into());
    }
    let old = req.installed.strip_prefix('v').unwrap_or(&req.installed);
    let new = req.available.strip_prefix('v').unwrap_or(&req.available);
    let (base, preview) = old
        .split_once('-')
        .map_or((old, None), |(n, p)| (n, Some(p)));
    if preview.is_some_and(|p| {
        payload.is_some()
            || req.automatic
            || p.is_empty()
            || !p
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b))
    }) {
        return Err("native_version_requires_review".into());
    }
    let a = stable(base)?;
    let b = stable(new)?;
    if b < a || b == a && preview.is_none() || req.automatic && a[0] != b[0] {
        return Err("native_version_requires_review".into());
    }
    let before = report::service_snapshot().await;
    let fetch = Fetch::new(req.github_token.as_deref())?;
    let activation = match payload {
        None => {
            let inspect = driver.inspect.as_deref().ok_or("invalid_native_inspect")?;
            if version_output(&invoke(inspect, &[], 120).await?)? != old {
                return Err("native_version_changed".into());
            }
            let command = driver
                .install
                .as_ref()
                .ok_or("invalid_native_install")?
                .iter()
                .map(|s| s.replace("{version}", new))
                .collect::<Vec<_>>();
            invoke(&command, &[], 1200).await?;
            if version_output(&invoke(inspect, &[], 120).await?)? != new {
                return Err("native_activation_failed".into());
            }
            Active::Probe
        }
        Some(r) => match req.release.as_str() {
            "codex" => packages::codex(r, old, new).await?,
            "nextcloud" => packages::nextcloud(r, old, new, &fetch).await?,
            "pve-exporter" => packages::exporter(r, old, new, &fetch).await?,
            "bun" | "node" | "github-cli" => {
                runtime::install(r, &req.release, old, new, &fetch, &driver.health)
                    .await?
            }
            _ => {
                let component = r["component"].as_str().unwrap_or(&req.release);
                if !binary::supported(component) {
                    return Err("unsupported_native_provider".into());
                }
                binary::install(
                    component,
                    program(text(r, "binary")?)?,
                    r["service"].as_str(),
                    old,
                    new,
                    &fetch,
                    &driver.health,
                )
                .await?
            }
        },
    };
    let health = match activation {
        Active::NoService => "not-checked",
        Active::Stopped => "preserved-stopped",
        Active::Verified => "passed",
        Active::Running | Active::Probe => {
            if matches!(req.release.as_str(), "loki" | "adguard-home") {
                tokio::time::timeout(Duration::from_secs(60), async {
                    while invoke(&driver.health, &[], 10).await.is_err() {
                        tokio::time::sleep(Duration::from_secs(2)).await;
                    }
                })
                .await
                .map_err(|_| match req.release.as_str() {
                    "loki" => "loki_readiness_failed",
                    _ => "adguard_home_readiness_failed",
                })?;
            } else {
                invoke(&driver.health, &[], 120).await?;
            }
            "passed"
        }
    };
    let changes = report::service_changes(before, report::service_snapshot().await);
    Ok(
        json!({"installed":req.available,"health":health,"restartChanges":changes,"rebootRequired":Path::new("/var/run/reboot-required").try_exists().ok()}),
    )
}
