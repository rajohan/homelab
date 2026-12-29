use super::{Active, Fetch, Result, active, archive, links, lock, version_output};
use crate::command;
use regex::Regex;
#[cfg(unix)]
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::io::Read;
use std::{
    fs::File,
    path::{Path, PathBuf},
    time::Duration,
};

/// The prefix of the directory a release is staged in, beside the program.
const STAGING: &str = ".homelab-update-";

/// Beside a pair of programs while their update is under way: the version each had and
/// the one both are given. An update that was cut short leaves it, and with it both
/// programs can return to what they were.
const UNFINISHED: &str = ".homelab-update-unfinished";

pub(super) fn supported(s: &str) -> bool {
    spec(s).is_some()
}
type Spec = (
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    Option<&'static str>,
);
fn spec(s: &str) -> Option<Spec> {
    Some(match s {
        "adguard-home" => (
            "AdguardTeam/AdGuardHome",
            "AdGuardHome_linux_{arch}.tar.gz",
            "AdGuardHome/AdGuardHome",
            "--version",
            Some("checksums.txt"),
        ),
        "adguardhome-sync" => (
            "bakito/adguardhome-sync",
            "adguardhome-sync_{v}_linux_{arch}.tar.gz",
            "adguardhome-sync",
            "--version",
            Some("checksums.txt"),
        ),
        "node-exporter" => (
            "prometheus/node_exporter",
            "node_exporter-{v}.linux-{arch}.tar.gz",
            "node_exporter-{v}.linux-{arch}/node_exporter",
            "--version",
            Some("sha256sums.txt"),
        ),
        "smartctl-exporter" => (
            "prometheus-community/smartctl_exporter",
            "smartctl_exporter-{v}.linux-{arch}.tar.gz",
            "smartctl_exporter-{v}.linux-{arch}/smartctl_exporter",
            "--version",
            Some("sha256sums.txt"),
        ),
        "blackbox-exporter" => (
            "prometheus/blackbox_exporter",
            "blackbox_exporter-{v}.linux-{arch}.tar.gz",
            "blackbox_exporter-{v}.linux-{arch}/blackbox_exporter",
            "--version",
            Some("sha256sums.txt"),
        ),
        "alertmanager" => (
            "prometheus/alertmanager",
            "alertmanager-{v}.linux-{arch}.tar.gz",
            "alertmanager-{v}.linux-{arch}/alertmanager",
            "--version",
            Some("sha256sums.txt"),
        ),
        "victoriametrics" => (
            "VictoriaMetrics/VictoriaMetrics",
            "victoria-metrics-linux-{arch}-v{v}.tar.gz",
            "victoria-metrics-prod",
            "-version",
            None,
        ),
        "vmalert" => (
            "VictoriaMetrics/VictoriaMetrics",
            "vmutils-linux-{arch}-v{v}.tar.gz",
            "vmalert-prod",
            "-version",
            None,
        ),
        "vmbackup" => (
            "VictoriaMetrics/VictoriaMetrics",
            "vmutils-linux-{arch}-v{v}.tar.gz",
            "vmbackup-prod",
            "-version",
            None,
        ),
        // Operator tools shipped in the same archives as the services above.
        "vmctl" => (
            "VictoriaMetrics/VictoriaMetrics",
            "vmutils-linux-{arch}-v{v}.tar.gz",
            "vmctl-prod",
            "-version",
            None,
        ),
        "vmrestore" => (
            "VictoriaMetrics/VictoriaMetrics",
            "vmutils-linux-{arch}-v{v}.tar.gz",
            "vmrestore-prod",
            "-version",
            None,
        ),
        "amtool" => (
            "prometheus/alertmanager",
            "alertmanager-{v}.linux-{arch}.tar.gz",
            "alertmanager-{v}.linux-{arch}/amtool",
            "--version",
            Some("sha256sums.txt"),
        ),
        "promtool" => (
            "prometheus/prometheus",
            "prometheus-{v}.linux-{arch}.tar.gz",
            "prometheus-{v}.linux-{arch}/promtool",
            "--version",
            Some("sha256sums.txt"),
        ),
        "alloy" => (
            "grafana/alloy",
            "alloy-linux-{arch}.zip",
            "alloy-linux-{arch}",
            "--version",
            None,
        ),
        "loki" => (
            "grafana/loki",
            "loki-linux-{arch}.zip",
            "loki-linux-{arch}",
            "-version",
            None,
        ),
        "traefik" => (
            "traefik/traefik",
            "traefik_v{v}_linux_{arch}.tar.gz",
            "traefik",
            "version",
            Some("traefik_v{v}_checksums.txt"),
        ),
        // One archive holds the service and its command line tool. Both are static
        // programs, and the archive is published for x86-64 only.
        "crowdsec" => (
            "crowdsecurity/crowdsec",
            "crowdsec-release.tgz",
            "crowdsec-v{v}/cmd/crowdsec/crowdsec",
            "-version",
            None,
        ),
        "cscli" => (
            "crowdsecurity/crowdsec",
            "crowdsec-release.tgz",
            "crowdsec-v{v}/cmd/crowdsec-cli/cscli",
            "version",
            None,
        ),
        // The host tool replaces its own executable. The running process keeps the old file.
        "homelab-host" => (
            "rajohan/homelab",
            "homelab-host-{v}-linux-{arch}.tar.gz",
            "homelab-host",
            "--version",
            None,
        ),
        _ => return None,
    })
}
async fn version(path: &Path, argument: &str, component: &str) -> Result<String> {
    let (status, text) = command::capture_with_timeout(
        path.to_str().ok_or("invalid_native_binary")?,
        [argument],
        true,
        Duration::from_secs(30),
    )
    .await?;
    if !status.success() {
        return Err("native_version_unavailable".into());
    }
    if matches!(component, "adguard-home" | "homelab-host") {
        return version_output(&text);
    }
    let pattern = match component {
        "victoriametrics" | "vmalert" | "vmbackup" | "vmctl" | "vmrestore" => format!(
            r"(?m)^{}-[0-9]{{8}}-[0-9]{{6}}-tags-v([0-9]+\.[0-9]+\.[0-9]+)-[0-9]+-g[0-9a-f]+\r?$",
            match component {
                "victoriametrics" => "victoria-metrics",
                // vmctl prefixes its build line.
                "vmctl" => "vmctl version vmctl",
                _ => component,
            }
        ),
        "traefik" => r"(?m)^Version:[ \t]+([0-9]+\.[0-9]+\.[0-9]+)[ \t]*\r?$".into(),
        // The version is followed by the commit it was built from.
        "crowdsec" | "cscli" => {
            r"(?m)^version: v([0-9]+\.[0-9]+\.[0-9]+)(?:-[0-9a-f]+)?\r?$".into()
        }
        _ => format!(
            r"(?m)^{},? version v?([0-9]+\.[0-9]+\.[0-9]+)(?:\s|$)",
            component.replace("-exporter", "_exporter")
        ),
    };
    let re = Regex::new(&pattern)?;
    let mut hits = re.captures_iter(&text);
    let hit = hits.next().ok_or("native_version_unavailable")?[1].to_owned();
    if hits.next().is_some() {
        return Err("ambiguous_native_version".into());
    }
    Ok(hit)
}
#[cfg(unix)]
fn signature(path: &Path, limit: u64) -> Result<(File, [u64; 6], String)> {
    use std::{
        fs::OpenOptions,
        os::{
            fd::AsRawFd,
            unix::fs::{MetadataExt, OpenOptionsExt},
        },
    };
    if !path.is_absolute() || path.canonicalize()? != path {
        return Err("native_path_changed".into());
    }
    let file = OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)?;
    let m = file.metadata()?;
    if !m.is_file() || m.mode() & 0o7000 != 0 {
        return Err("invalid_native_binary".into());
    }
    if m.len() > limit {
        return Err("native_binary_too_large".into());
    }
    #[cfg(target_os = "linux")]
    if unsafe { libc::flistxattr(file.as_raw_fd(), std::ptr::null_mut(), 0) } != 0 {
        return Err("native_binary_attributes".into());
    }
    let mut hash = Sha256::new();
    let mut read = (&file).take(limit + 1);
    let mut buf = [0u8; 65536];
    let mut count = 0;
    loop {
        let n = read.read(&mut buf)?;
        if n == 0 {
            break;
        };
        count += n;
        hash.update(&buf[..n]);
    }
    if count as u64 != m.len() {
        return Err("native_binary_changed".into());
    }
    Ok((
        file,
        [
            m.dev(),
            m.ino(),
            m.ctime() as u64,
            m.ctime_nsec() as u64,
            m.mode().into(),
            m.uid().into(),
        ],
        hex::encode(hash.finalize()),
    ))
}
#[cfg(not(unix))]
fn signature(_: &Path, _: u64) -> Result<(File, [u64; 6], String)> {
    Err("native_install_requires_linux".into())
}

/// Downloads the release `new` of `component`, verifies it against the published digest
/// and unpacks its program as a private file in a new directory under `parent`.
async fn release(
    component: &str,
    parent: &Path,
    new: &str,
    fetch: &Fetch<'_>,
    preview: Option<&homelab_versions::preview::Archives>,
) -> Result<(tempfile::TempDir, std::path::PathBuf)> {
    let (repo, asset, member, _, sums) =
        spec(component).ok_or("unknown_native_provider")?;
    let adguard = component == "adguard-home";
    let arch = super::architecture().await?;
    let render = |s: &str| s.replace("{v}", new).replace("{arch}", &arch);
    let asset = render(asset);
    let member = render(member);
    let sums = sums.map(render);
    let tag = format!("v{new}");
    let base = format!("https://github.com/{repo}/releases/download/{tag}/");
    let (url, checksum) = if let Some(preview) = preview {
        let approved = preview
            .digest(new, &arch)
            .filter(|_| component == "homelab-host")
            .ok_or("native_version_requires_review")?;
        let published = fetch.github_asset(repo, &tag, &asset, None, true).await?;
        if published.1 != approved {
            return Err("release_metadata_changed".into());
        }
        published
    } else if adguard {
        (
            format!("{base}{asset}"),
            fetch.sums(&format!("{base}checksums.txt"), &asset).await?,
        )
    } else {
        fetch.github(repo, &tag, &asset, sums.as_deref()).await?
    };
    let dir = tempfile::Builder::new()
        .prefix(STAGING)
        .tempdir_in(parent)?;
    let mut package = tempfile::tempfile_in(dir.path())?;
    let download_limit = if adguard { 100 << 20 } else { 512 << 20 };
    if fetch.copy(&url, download_limit, &mut package).await? != checksum {
        return Err("release_integrity_failed".into());
    }
    let staged = dir.path().join("application");
    archive::single(
        package,
        &asset,
        &member,
        &staged,
        limit(component),
        if adguard { 128 << 20 } else { 4 << 30 },
    )?;
    archive::linux_binary(&staged)?;
    super::chmod(&staged, 0o700)?;
    Ok((dir, staged))
}

/// Removes what an installer that was killed left in the directory. Whoever stages a
/// release there holds the directory's lock, so under it nothing found is in use.
fn sweep(parent: &Path) -> Result<()> {
    for entry in std::fs::read_dir(parent)? {
        let entry = entry?;
        let staging = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(STAGING));
        if staging && entry.file_type()?.is_dir() {
            std::fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// The largest program file accepted for the component.
fn limit(component: &str) -> u64 {
    if component == "adguard-home" {
        100 << 20
    } else {
        1 << 30
    }
}

/// Installs a program this host does not have yet at its registered path, as root's
/// file with mode 0755. A stable path becomes a link to the version beside it, as after
/// an update. Nothing is started: the unit and its configuration are host files.
pub(super) async fn first(
    component: &str,
    path: &Path,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<()> {
    let (_, _, _, arg, _) = spec(component).ok_or("unknown_native_provider")?;
    let parent = path.parent().ok_or("invalid_native_path")?;
    if !path.is_absolute() {
        return Err("invalid_native_path".into());
    }
    std::fs::create_dir_all(parent)?;
    let _lock = lock(parent)?;
    sweep(parent)?;
    if !vacant(path)? {
        return Err("native_program_present".into());
    }
    let (dir, staged) = release(component, parent, new, fetch, None).await?;
    if version(&staged, arg, component).await? != new {
        return Err("native_version_changed".into());
    }
    super::chmod(&staged, 0o755)?;
    File::open(&staged)?.sync_all()?;
    if links::stable(path) {
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.ok_or("invalid_native_path")?;
        let file = format!("{name}-{new}");
        let fresh = parent.join(&file);
        if !links::versioned(name, &file) {
            return Err("native_version_changed".into());
        }
        // A file of that name without its link is what an installation that was
        // interrupted left. The release that was just checked takes its place.
        std::fs::rename(&staged, &fresh)?;
        if let Err(e) = links::point(path, &fresh, dir.path()) {
            let _ = std::fs::remove_file(&fresh);
            return Err(e);
        }
    } else {
        std::fs::rename(&staged, path)?;
    }
    File::open(parent)?.sync_all()?;
    Ok(())
}

pub(super) struct Activation<'a> {
    pub service: Option<&'a str>,
    pub health: &'a [String],
    pub automatic: bool,
    pub preview: Option<&'a homelab_versions::preview::Archives>,
}

pub(super) async fn install(
    component: &str,
    path: &Path,
    activation: Activation<'_>,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<Active> {
    let Activation {
        service,
        health,
        automatic,
        preview,
    } = activation;
    let (_, _, _, arg, _) = spec(component).ok_or("unknown_native_provider")?;
    let parent = path.parent().ok_or("invalid_native_path")?;
    let _lock = lock(parent)?;
    sweep(parent)?;
    let limit = limit(component);
    // A stable path links to the installed version. The new one is then added beside it.
    let linked = links::current(path)?;
    if let (true, Some(service)) = (linked.is_some() || links::stable(path), service) {
        // Until systemd has loaded the unit that names the stable path, a restart would
        // bring back the old file while that path already answers with the new version.
        let (_, loaded) = command::capture(
            "/usr/bin/systemctl",
            ["show", "--property", "ExecStart", "--value", service],
            false,
        )
        .await?;
        let link = path.to_str().ok_or("invalid_native_path")?;
        if !loaded.contains(&format!("path={link} ;")) {
            return Err("native_path_changed".into());
        }
    }
    let installed = linked.as_deref().unwrap_or(path);
    let (original, identity, prior_hash) = signature(installed, limit)?;
    if version(path, arg, component).await? != old {
        return Err("native_version_changed".into());
    }
    let was = active(service).await?;
    // Activation restarts the running exporter as part of this install, before
    // any later needrestart follow-up could protect an active scrape.
    let exporter = if automatic
        && was == Active::Running
        && service == Some("node-exporter.service")
    {
        Some(crate::maintenance::idle_exporter().await?)
    } else {
        None
    };
    let dns = if was == Active::Running && service == Some("AdGuardHome.service") {
        Some(crate::maintenance::dns_preflight().await?)
    } else {
        None
    };
    let (dir, staged) = release(component, parent, new, fetch, preview).await?;
    if version(&staged, arg, component).await? != new
        || version(path, arg, component).await? != old
        || active(service).await? != was
    {
        return Err("native_install_changed".into());
    }
    let (_file, identity_now, hash_now) = signature(installed, limit)?;
    if identity_now != identity || hash_now != prior_hash {
        return Err("native_binary_changed".into());
    }
    let stage = File::open(&staged)?;
    #[cfg(target_os = "linux")]
    crate::files::copy_access(&stage, Some(&original))?;
    #[cfg(not(target_os = "linux"))]
    let _ = original;
    stage.sync_all()?;
    if component == "homelab-host" {
        // The new release carries this host's scripts and units. It first has to be able
        // to compare them all, so a host it cannot handle keeps its tool and stays pending.
        let tool = staged.to_str().ok_or("invalid_native_path")?;
        crate::software::run(tool, &["host-files"], 300).await?;
    }
    if let Some(expected) = exporter
        && crate::maintenance::idle_exporter().await? != expected
    {
        return Err("usage-unknown".into());
    }
    if let Some(expected) = &dns
        && &crate::maintenance::dns_preflight().await? != expected
    {
        return Err("dns_activation_changed".into());
    }
    // A program that is still a plain file at its stable path becomes a link to that
    // same file first, so this update can return to it like any later one.
    let linked = match linked {
        None if links::stable(path) => Some(links::keep(path, old, dir.path())?),
        linked => linked,
    };
    let fresh = match &linked {
        None => {
            std::fs::rename(&staged, path)?;
            None
        }
        Some(previous) => {
            let name = path.file_name().and_then(|name| name.to_str());
            let name = name.ok_or("invalid_native_path")?;
            let file = format!("{name}-{new}");
            let fresh = parent.join(&file);
            if !links::versioned(name, &file) || fresh == *previous {
                return Err("native_version_changed".into());
            }
            std::fs::rename(&staged, &fresh)?;
            if let Err(e) = links::point(path, &fresh, dir.path()) {
                // The link may name the new version already, which nothing has verified.
                let _ = links::point(path, previous, dir.path());
                discard(path, &fresh);
                return Err(e);
            }
            Some(fresh)
        }
    };
    File::open(parent)?.sync_all()?;
    let restart = async || match service.filter(|_| was == Active::Running) {
        Some(service) => {
            crate::software::run("/usr/bin/systemctl", &["restart", service], 120)
                .await
                .map(drop)
        }
        None => Ok(()),
    };
    let started = restart().await;
    let mut works = started.is_ok()
        && version(path, arg, component)
            .await
            .is_ok_and(|found| found == new)
        && active(service).await.is_ok_and(|state| state == was);
    let probed = linked.is_some() && was == Active::Running && !health.is_empty();
    if works && probed {
        // A service can start and still not work. While the version it replaced is one
        // rename away, the target's own health command decides.
        works = super::readiness(health, "native_activation_failed")
            .await
            .is_ok();
    }
    if !works {
        if let (Some(previous), Some(fresh)) = (&linked, &fresh) {
            // Back to the version that ran before, which is still in place.
            links::point(path, previous, dir.path())?;
            let _ = restart().await;
            let _ = std::fs::remove_file(fresh);
        }
        started?;
        return Err("native_activation_failed".into());
    }
    if let Some(check) = dns {
        super::readiness(&check.health, "dns_health_failed").await?;
    }
    if let (Some(previous), Some(fresh)) = (&linked, &fresh) {
        // The replaced version stays for a manual return; older ones go.
        links::prune(path, [previous, fresh])?;
    }
    if component == "homelab-host" {
        // Written by the installed tool, because the new units call verbs only it has.
        // A run that fails leaves a marker, and the host's retry timer finishes it.
        let tool = path.to_str().ok_or("invalid_native_path")?;
        if crate::software::run(tool, &["host-files", "--apply"], 300)
            .await
            .is_err()
        {
            return Err("host_files_not_applied".into());
        }
    }
    // The probe above is the one that could still return to the old version, so the
    // caller does not probe a second time after that is no longer possible.
    Ok(if probed { Active::Verified } else { was })
}

/// The version of the program at `path`, or nothing when no program is there.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(super) async fn installed(component: &str, path: &Path) -> Result<Option<String>> {
    let (_, _, _, arg, _) = spec(component).ok_or("unknown_native_provider")?;
    if vacant(path)? {
        return Ok(None);
    }
    version(path, arg, component).await.map(Some)
}

/// Whether no program is at `path`: nothing is there, or a link that leads nowhere.
fn vacant(path: &Path) -> Result<bool> {
    match std::fs::symlink_metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.into()),
        Ok(found) => Ok(found.is_symlink() && !path.exists()),
    }
}

/// One program of a pair while both are updated.
struct Half<'a> {
    component: &'a str,
    path: &'a Path,
    argument: &'static str,
    /// The version it had.
    found: String,
    /// Its new version, unpacked and verified, until it takes its place.
    staged: Option<(tempfile::TempDir, PathBuf)>,
    /// The file its stable path led to, and the one it leads to now.
    switched: Option<(PathBuf, PathBuf)>,
}

/// Points every program that was switched back at the version it had, and says
/// whether every one of them is back. Only then may the record of the update go.
fn back(halves: &[Half], scratch: &Path) -> bool {
    let mut returned = true;
    for half in halves {
        if let Some((previous, fresh)) = &half.switched {
            returned = links::point(half.path, previous, scratch).is_ok() && returned;
            discard(half.path, fresh);
        }
    }
    returned
}

/// Removes the new version of a program, unless its stable path still leads to it. A
/// link that could not be switched back names that file, and without it the program
/// would not start. A path that cannot be read counts as still leading to it.
fn discard(path: &Path, fresh: &Path) {
    let leads = match std::fs::read_link(path) {
        Ok(target) => target.file_name() == fresh.file_name(),
        // A plain file at the stable path is the program itself.
        Err(e) => e.kind() != std::io::ErrorKind::InvalidInput,
    };
    if !leads {
        let _ = std::fs::remove_file(fresh);
    }
}

/// The record of an update goes, and its going reaches the disk: a record that came
/// back after a power loss would have the next update undo one that had finished.
fn settled(record: &Path, parent: &Path) -> Result<()> {
    std::fs::remove_file(record)?;
    File::open(parent)?.sync_all()?;
    Ok(())
}

/// Whether an update of the pair beside `program` was cut short before the new pair
/// had answered.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(super) fn pending(program: &Path) -> bool {
    program
        .parent()
        .is_some_and(|parent| parent.join(UNFINISHED).exists())
}

/// Takes back an update of the pair that was cut short: each program returns to the
/// version the record names, and a service that runs is started again with them.
/// Returns whether there was such an update.
#[cfg_attr(not(target_os = "linux"), expect(dead_code))]
pub(super) async fn unfinished(programs: [&Path; 2], service: &str) -> Result<bool> {
    let parent = programs[0].parent().ok_or("invalid_native_path")?;
    let _lock = lock(parent)?;
    sweep(parent)?;
    undo(programs, parent, service).await
}

async fn undo(programs: [&Path; 2], parent: &Path, service: &str) -> Result<bool> {
    let record = parent.join(UNFINISHED);
    let text = match std::fs::read_to_string(&record) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(false),
        found => found?,
    };
    let noted: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    let scratch = tempfile::Builder::new()
        .prefix(STAGING)
        .tempdir_in(parent)?;
    let new = noted["new"].as_str().unwrap_or_default();
    for (index, path) in programs.into_iter().enumerate() {
        let name = path.file_name().and_then(|name| name.to_str());
        let name = name.ok_or("invalid_native_path")?;
        let had = noted["had"][index].as_str().unwrap_or_default();
        let (previous, fresh) = (format!("{name}-{had}"), format!("{name}-{new}"));
        if previous == fresh
            || !links::versioned(name, &previous)
            || !links::versioned(name, &fresh)
        {
            continue;
        }
        let (previous, fresh) = (parent.join(previous), parent.join(fresh));
        // Without the version it had there is nothing to return to, and the program
        // stays as it is.
        if !std::fs::symlink_metadata(&previous).is_ok_and(|found| found.is_file()) {
            continue;
        }
        if std::fs::symlink_metadata(path)?.is_symlink() {
            links::point(path, &previous, scratch.path())?;
        }
        match std::fs::remove_file(&fresh) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        }
    }
    File::open(parent)?.sync_all()?;
    let _ =
        crate::software::run("/usr/bin/systemctl", &["reset-failed", service], 20).await;
    crate::software::run("/usr/bin/systemctl", &["try-restart", service], 120).await?;
    settled(&record, parent)?;
    Ok(true)
}

/// Two programs that come from one release and only work together, such as CrowdSec
/// and its command line tool, which share one database. Whichever of them the update
/// names, both end at `new`. When the service does not come back healthy with the new
/// pair, both return to the versions they had, and the service is started with those.
/// An update that is cut short before that is taken back by the next one, or by the
/// setup of the feature that owns the pair.
pub(super) async fn pair(
    programs: [(&str, &Path); 2],
    requested: &str,
    activation: Activation<'_>,
    old: &str,
    new: &str,
    fetch: &Fetch<'_>,
) -> Result<Active> {
    let Activation {
        service, health, ..
    } = activation;
    let service = service.ok_or("invalid_installer_recipe")?;
    let parent = programs[0].1.parent().ok_or("invalid_native_path")?;
    if programs
        .iter()
        .any(|(_, path)| path.parent() != Some(parent) || !links::stable(path))
    {
        return Err("invalid_native_path".into());
    }
    let _lock = lock(parent)?;
    sweep(parent)?;
    undo([programs[0].1, programs[1].1], parent, service).await?;
    // As for a single program: the unit must name the stable path before it is a link.
    let (_, loaded) = command::capture(
        "/usr/bin/systemctl",
        ["show", "--property", "ExecStart", "--value", service],
        false,
    )
    .await?;
    let link = programs[0].1.to_str().ok_or("invalid_native_path")?;
    if !loaded.contains(&format!("path={link} ;")) {
        return Err("native_path_changed".into());
    }
    let was = active(Some(service)).await?;
    let mut halves = Vec::new();
    let mut originals = Vec::new();
    for (component, path) in programs {
        let (_, _, _, argument, _) = spec(component).ok_or("unknown_native_provider")?;
        let linked = links::current(path)?;
        let (original, identity, hash) =
            signature(linked.as_deref().unwrap_or(path), limit(component))?;
        let found = version(path, argument, component).await?;
        // The update of the other program may have brought this one along already.
        if component == requested && found != old && found != new {
            return Err("native_version_changed".into());
        }
        // The other program is brought along to this release, never taken back to it.
        let behind = super::stable(&found)
            .is_ok_and(|had| super::stable(new).is_ok_and(|to| had < to));
        if component != requested && found != new && !behind {
            return Err("native_version_changed".into());
        }
        originals.push((original, identity, hash));
        halves.push(Half {
            component,
            path,
            argument,
            found,
            staged: None,
            switched: None,
        });
    }
    for half in &mut halves {
        if half.found != new {
            let staged = release(half.component, parent, new, fetch, None).await?;
            if version(&staged.1, half.argument, half.component).await? != new {
                return Err("native_version_changed".into());
            }
            half.staged = Some(staged);
        }
    }
    if active(Some(service)).await? != was {
        return Err("native_install_changed".into());
    }
    for (half, (original, identity, hash)) in halves.iter().zip(&originals) {
        let linked = links::current(half.path)?;
        let installed = linked.as_deref().unwrap_or(half.path);
        let (_file, identity_now, hash_now) =
            signature(installed, limit(half.component))?;
        if identity_now != *identity
            || hash_now != *hash
            || version(half.path, half.argument, half.component).await? != half.found
        {
            return Err("native_binary_changed".into());
        }
        if let Some((_, staged)) = &half.staged {
            let stage = File::open(staged)?;
            #[cfg(target_os = "linux")]
            crate::files::copy_access(&stage, Some(original))?;
            #[cfg(not(target_os = "linux"))]
            let _ = original;
            stage.sync_all()?;
        }
    }
    let scratch = tempfile::Builder::new()
        .prefix(STAGING)
        .tempdir_in(parent)?;
    // On record before either program changes, until the new pair has answered.
    let record = parent.join(UNFINISHED);
    let noted =
        serde_json::json!({"had": [halves[0].found, halves[1].found], "new": new});
    let draft = scratch.path().join("record");
    std::fs::write(&draft, noted.to_string())?;
    File::open(&draft)?.sync_all()?;
    std::fs::rename(&draft, &record)?;
    File::open(parent)?.sync_all()?;
    let switch = |half: &mut Half| -> Result<()> {
        let Some((_dir, staged)) = half.staged.take() else {
            return Ok(());
        };
        // A program that is still a plain file becomes a link to that same file first,
        // so it can return to it.
        let previous = match links::current(half.path)? {
            Some(previous) => previous,
            None => links::keep(half.path, &half.found, scratch.path())?,
        };
        let name = half.path.file_name().and_then(|name| name.to_str());
        let name = name.ok_or("invalid_native_path")?;
        let file = format!("{name}-{new}");
        let fresh = parent.join(&file);
        if !links::versioned(name, &file) || fresh == previous {
            return Err("native_version_changed".into());
        }
        std::fs::rename(&staged, &fresh)?;
        // On record before the link moves: a link that may already name the new
        // version is one to take back.
        half.switched = Some((previous, fresh.clone()));
        links::point(half.path, &fresh, scratch.path())
    };
    for index in 0..halves.len() {
        if let Err(e) = switch(&mut halves[index]) {
            // The service still runs the pair it had.
            if back(&halves, scratch.path()) {
                let _ = settled(&record, parent);
            }
            return Err(e);
        }
    }
    if let Err(e) = File::open(parent).and_then(|parent| parent.sync_all()) {
        if back(&halves, scratch.path()) {
            let _ = settled(&record, parent);
        }
        return Err(e.into());
    }
    let restart = async || match was {
        Active::Running => {
            // A start the update asks for does not count against the unit's own
            // limit on repeated starts.
            let _ = crate::software::run(
                "/usr/bin/systemctl",
                &["reset-failed", service],
                20,
            )
            .await;
            crate::software::run("/usr/bin/systemctl", &["restart", service], 120)
                .await
                .map(drop)
        }
        _ => Ok(()),
    };
    let started = restart().await;
    let mut works =
        started.is_ok() && active(Some(service)).await.is_ok_and(|s| s == was);
    for half in &halves {
        works = works
            && version(half.path, half.argument, half.component)
                .await
                .is_ok_and(|found| found == new);
    }
    let probed = was == Active::Running && !health.is_empty();
    if works && probed {
        // The health command of either target asks the tool to sign in to the service,
        // which only a pair that works together answers.
        works = super::readiness(health, "native_activation_failed")
            .await
            .is_ok();
    }
    if !works {
        let returned = back(&halves, scratch.path());
        // The record stays until the service runs the pair it had again.
        if restart().await.is_ok() && returned {
            let _ = settled(&record, parent);
        }
        started?;
        return Err("native_activation_failed".into());
    }
    settled(&record, parent)?;
    for half in &halves {
        if let Some((previous, fresh)) = &half.switched {
            links::prune(half.path, [previous, fresh])?;
        }
    }
    Ok(if probed { Active::Verified } else { was })
}
