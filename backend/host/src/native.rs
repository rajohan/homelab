mod archive;
mod binary;
mod bootloader;
pub(crate) use bootloader::{Observed as Bootloader, observe as bootloader};
mod download;
mod links;
mod nextcloud_apps;
pub(crate) use nextcloud_apps::{
    App as NextcloudApp, PREFIX as NEXTCLOUD_APP, check as nextcloud_apps_check,
    observe as nextcloud_apps,
};
mod packages;
pub(crate) use packages::exporter_environment;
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
    preview: Option<homelab_versions::preview::Archives>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Driver {
    item: String,
    release: String,
    recipe: Value,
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
/// The release that Nextcloud's update server offers this host's Nextcloud, asked as its
/// update asks: `None` when the server offers nothing yet. `version_file` and `installed`
/// are what the software inventory read; an installation other than the one this host's
/// Nextcloud target updates, or a different version, gets no answer.
pub(crate) async fn nextcloud_offer(
    version_file: &Path,
    installed: &str,
) -> Result<Option<String>> {
    let driver: Driver = software::native_program("nextcloud")?;
    let recipe = &driver.recipe;
    let dir = Path::new(text(recipe, "directory")?);
    if version_file != dir.join("version.php") {
        return Err("native_recipe_changed".into());
    }
    let fetch = Fetch::new(None)?;
    // The inventory answers the worker within its own time limit.
    let (found, offered) = tokio::time::timeout(
        Duration::from_secs(10),
        packages::offer(dir, text(recipe, "php")?, &fetch),
    )
    .await
    .map_err(|_| "release_download_timeout")??;
    if found != installed {
        return Err("nextcloud_version_changed".into());
    }
    Ok(offered.map(|release| release.version))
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
    let path = driver.recipe["binary"].as_str();
    let Some(path) = path.filter(|_| name != "homelab-host" && binary::supported(name))
    else {
        return Err("unsupported_native_provider".into());
    };
    stable(version)?;
    binary::first(name, Path::new(path), version, &Fetch::new(None)?).await
}
/// CrowdSec and its command line tool: one release, one database, one version.
const PAIR: [&str; 2] = ["crowdsec", "cscli"];

fn pair() -> Result<[Driver; 2]> {
    Ok([
        software::native_program(PAIR[0])?,
        software::native_program(PAIR[1])?,
    ])
}

/// The versions of CrowdSec and its command line tool on this host, in that order.
/// `None` is a program that is not installed.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(crate) async fn crowdsec() -> Result<[Option<String>; 2]> {
    let [service, tool] = pair()?;
    Ok([
        binary::installed(PAIR[0], Path::new(text(&service.recipe, "binary")?)).await?,
        binary::installed(PAIR[1], Path::new(text(&tool.recipe, "binary")?)).await?,
    ])
}

/// Whether an update of the pair was cut short before the new pair had answered.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(crate) fn crowdsec_pending() -> bool {
    pair().is_ok_and(|[service, _]| {
        text(&service.recipe, "binary")
            .is_ok_and(|program| binary::pending(Path::new(program)))
    })
}

/// Takes such an update back: both programs return to the version they had. Returns
/// whether that was done.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(crate) async fn crowdsec_unfinished() -> bool {
    let Ok([service, tool]) = pair() else {
        return false;
    };
    let (Ok(first), Ok(second), Some(unit)) = (
        text(&service.recipe, "binary"),
        text(&tool.recipe, "binary"),
        service.recipe["service"].as_str(),
    ) else {
        return false;
    };
    binary::unfinished([Path::new(first), Path::new(second)], unit)
        .await
        .unwrap_or(false)
}

/// The health command of the pair: the tool signs in to the service.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(crate) fn crowdsec_health() -> Result<Vec<String>> {
    Ok(pair()?[0].health.clone())
}

/// Wait for a newly started service to answer its own probe.
async fn readiness(check: &[String], failure: &'static str) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(60), async {
        while invoke(check, &[], 10).await.is_err() {
            tokio::time::sleep(Duration::from_secs(2)).await;
        }
    })
    .await
    .map_err(|_| failure.into())
}

pub(crate) async fn install(req: Request) -> Result<Value> {
    if req.preview.is_some() && req.release != "homelab-host" {
        return Err("native_version_requires_review".into());
    }
    let driver: Driver = match software::recipe(&req.recipe, "native") {
        // Self updates can cross a target revision. Only use this host's own
        // compiled installer when the later recipe is not yet known here.
        Err(_) if req.release == "homelab-host" => {
            software::native_program("homelab-host")?
        }
        found => found?,
    };
    let recipe = &driver.recipe;
    let item = match driver.item.strip_suffix('*') {
        // One target updates every app Nextcloud installed from its app store.
        Some(nextcloud_apps::PREFIX) => req.item.starts_with(nextcloud_apps::PREFIX),
        Some(_) => false,
        None => driver.item == req.item,
    };
    if !item || driver.release != req.release || recipe["application"] != req.release {
        return Err("native_recipe_changed".into());
    }
    let old = req.installed.strip_prefix('v').unwrap_or(&req.installed);
    let new = req.available.strip_prefix('v').unwrap_or(&req.available);
    // The PVE exporter's environment follows the lock in the repository, whose digest
    // follows the exporter's version after `+`. Another lock for the same release is an
    // update too.
    let (labels, old, new) = if req.release == "pve-exporter" {
        let (a, x) = old
            .split_once('+')
            .ok_or("native_version_requires_review")?;
        let (b, y) = new
            .split_once('+')
            .ok_or("native_version_requires_review")?;
        (Some((old, new, x != y)), a, b)
    } else {
        (None, old, new)
    };
    let relocked = labels.is_some_and(|(_, _, changed)| changed);
    // A bootloader release is named by the day it was built, and it flashes at the next
    // restart, so it is installed only by hand.
    if req.release == "rpi-eeprom" {
        let day = |s: &str| {
            chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d")
                .map_err(|_| "native_version_requires_review")
        };
        if req.automatic || day(new)? <= day(old)? {
            return Err("native_version_requires_review".into());
        }
    } else if req.release == "nextcloud-app" {
        if !nextcloud_apps::reviewed(old, new, req.automatic) {
            return Err("native_version_requires_review".into());
        }
    } else if req.release == "homelab-host" {
        req.check_host_version(old, new)?;
    } else {
        if old.contains('-') {
            return Err("native_version_requires_review".into());
        }
        let a = stable(old)?;
        let b = stable(new)?;
        if b < a || b == a && !relocked || req.automatic && a[0] != b[0] {
            return Err("native_version_requires_review".into());
        }
    }
    // Core and app updates share the backup lock through the health check.
    // Between prepare and resume only the persisted pause remains.
    let _site = if matches!(req.release.as_str(), "nextcloud" | "nextcloud-app") {
        let guard = lock(Path::new(text(recipe, "directory")?))
            .map_err(|_| "nextcloud_lock_unavailable")?;
        match std::fs::symlink_metadata(crate::backup::NEXTCLOUD_PAUSE) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return Err("nextcloud_lock_unavailable".into()),
            Ok(_) => return Err("nextcloud_backup_paused".into()),
        }
        Some(guard)
    } else {
        None
    };
    let before = report::service_snapshot().await;
    let fetch = Fetch::new(req.github_token.as_deref())?;
    let activation = match req.release.as_str() {
        "nextcloud" => packages::nextcloud(recipe, old, new, &fetch).await?,
        "pve-exporter" => {
            let (old, new, _) = labels.ok_or("native_recipe_changed")?;
            packages::exporter(recipe, old, new).await?
        }
        "code-server" => packages::package(recipe, old, new, &fetch).await?,
        "rpi-eeprom" => bootloader::install(recipe, old, new).await?,
        "nextcloud-app" => nextcloud_apps::install(recipe, &req.item, old, new).await?,
        "bun" | "node" | "github-cli" => {
            runtime::install(recipe, &req.release, old, new, &fetch, &driver.health)
                .await?
        }
        _ => {
            let component = recipe["component"].as_str().unwrap_or(&req.release);
            if !binary::supported(component) {
                return Err("unsupported_native_provider".into());
            }
            let activation = binary::Activation {
                service: recipe["service"].as_str(),
                health: &driver.health,
                automatic: req.automatic,
                preview: req.preview.as_ref(),
            };
            if PAIR.contains(&component) {
                // CrowdSec and its command line tool are updated as one.
                let [service, tool] = pair()?;
                let programs = [
                    (PAIR[0], program(text(&service.recipe, "binary")?)?),
                    (PAIR[1], program(text(&tool.recipe, "binary")?)?),
                ];
                let activation = binary::Activation {
                    service: service.recipe["service"].as_str(),
                    ..activation
                };
                binary::pair(programs, component, activation, old, new, &fetch).await?
            } else {
                let path = program(text(recipe, "binary")?)?;
                binary::install(component, path, activation, old, new, &fetch).await?
            }
        }
    };
    let health = match activation {
        Active::NoService => "not-checked",
        Active::Stopped => "preserved-stopped",
        Active::Verified => "passed",
        Active::Running | Active::Probe => {
            if matches!(req.release.as_str(), "loki" | "adguard-home") {
                let failure = match req.release.as_str() {
                    "loki" => "loki_readiness_failed",
                    _ => "adguard_home_readiness_failed",
                };
                readiness(&driver.health, failure).await?;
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

impl Request {
    fn check_host_version(&self, old: &str, new: &str) -> Result<()> {
        use homelab_versions::product::{STABLE, parse};
        let before = parse(old).ok_or("native_version_requires_review")?;
        let after = parse(new).ok_or("native_version_requires_review")?;
        let approved = match &self.preview {
            Some(p) => !self.automatic && p.matches(&self.available),
            None => {
                after.build == STABLE
                    && (!self.automatic
                        || before.build == STABLE && before.core[0] == after.core[0])
            }
        };
        if !approved || after <= before {
            return Err("native_version_requires_review".into());
        }
        Ok(())
    }
}

/// One release of the host tool's archive: its published digest, its size and the
/// checksums of the programs in it.
#[derive(Clone, serde::Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Archive {
    pub version: String,
    pub architecture: String,
    pub digest: String,
    pub size: u64,
    pub programs: std::collections::BTreeMap<String, String>,
}
impl Archive {
    pub fn url(&self) -> String {
        format!(
            "https://github.com/rajohan/homelab/releases/download/v{0}/homelab-host-{0}-linux-{1}.tar.gz",
            self.version, self.architecture
        )
    }
    fn valid(&self) -> bool {
        homelab_versions::product::parse(&self.version).is_some()
            && matches!(self.architecture.as_str(), "amd64" | "arm64")
            && software::hex(&self.digest, 64)
            && (1..=512 << 20).contains(&self.size)
            && (1..=8).contains(&self.programs.len())
            && self.programs.iter().all(|(name, sum)| {
                (1..=64).contains(&name.len())
                    && name.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                    && software::hex(sum, 64)
            })
    }
}
const ARCHIVES: &str = "/var/cache/homelab-host";

/// The archive of this host tool's own release first, then the earlier releases this
/// host has seen. The first call after an update of the host tool downloads the archive
/// and verifies it against the published digest; the answer is kept in a file only root
/// can write.
pub(crate) async fn archives() -> Result<Vec<Archive>> {
    let version = env!("CARGO_PKG_VERSION");
    let architecture = architecture().await?;
    let record = Path::new(ARCHIVES).join("archives.json");
    let mut known: Vec<Archive> = std::fs::read(&record)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    known.retain(|a| a.valid() && a.architecture == architecture);
    if let Some(at) = known.iter().position(|a| a.version == version) {
        known[..=at].rotate_right(1);
        return Ok(known);
    }
    let mut own = Archive {
        version: version.into(),
        architecture,
        digest: String::new(),
        size: 0,
        programs: Default::default(),
    };
    let fetch = Fetch::new(None)?;
    let url = own.url();
    let asset = url.rsplit('/').next().unwrap_or_default();
    let (found, digest) = fetch.own_archive(asset).await?;
    if found != url {
        return Err("release_metadata_changed".into());
    }
    std::fs::create_dir_all(ARCHIVES)?;
    chmod(Path::new(ARCHIVES), 0o700)?;
    let dir = tempfile::Builder::new()
        .prefix(".archive-")
        .tempdir_in(ARCHIVES)?;
    let mut package = tempfile::tempfile_in(dir.path())?;
    if fetch.copy(&url, 512 << 20, &mut package).await? != digest {
        return Err("release_integrity_failed".into());
    }
    own.size = package.metadata()?.len();
    own.digest = digest;
    let list = dir.path().join("SHA256SUMS");
    archive::single(package, asset, "SHA256SUMS", &list, 4096, 4 << 30)?;
    for line in std::fs::read_to_string(&list)?.lines() {
        let mut parts = line.split_whitespace();
        let (Some(sum), Some(name), None) = (parts.next(), parts.next(), parts.next())
        else {
            return Err("invalid_release_checksums".into());
        };
        if own.programs.insert(name.into(), sum.into()).is_some() {
            return Err("invalid_release_checksums".into());
        }
    }
    if !own.valid() {
        return Err("invalid_release_checksums".into());
    }
    known.insert(0, own);
    known.truncate(8);
    let mut file = tempfile::NamedTempFile::new_in(ARCHIVES)?;
    std::io::Write::write_all(&mut file, &serde_json::to_vec(&known)?)?;
    file.as_file().sync_all()?;
    file.persist(&record).map_err(|e| e.error)?;
    Ok(known)
}
