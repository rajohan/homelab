use super::{Metrics, Service};
use crate::{Result, command};
use reqwest_mcp::{Client, StatusCode, header::HOST, redirect::Policy};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    io::Read,
    net::{Ipv4Addr, SocketAddr, TcpStream},
    path::Path,
    time::Duration,
};

const PROPERTIES: &str = "--property=LoadState,ActiveState,SubState,MainPID,NRestarts,ActiveEnterTimestampMonotonic,Result,ExecMainExitTimestampMonotonic";

async fn output(executable: &str, args: &[&str], seconds: u64) -> Result<String> {
    let (status, text) = command::capture_with_timeout(
        executable,
        args,
        false,
        Duration::from_secs(seconds),
    )
    .await?;
    if !status.success() || text.len() > 65_536 {
        return Err("native_health_probe_failed".into());
    }
    Ok(text)
}

struct Unit {
    present: bool,
    main_pid: u64,
    running: bool,
    restarts: u64,
    entered: f64,
    exited: f64,
    successful: bool,
}

impl Unit {
    async fn observe(name: &str, boot_epoch: f64) -> Result<Self> {
        let text = output("/usr/bin/systemctl", &["show", name, PROPERTIES], 12).await?;
        let fields: BTreeMap<_, _> = text
            .lines()
            .filter_map(|line| line.split_once('='))
            .collect();
        let number = |key| fields.get(key).copied().unwrap_or("0").parse::<u64>();
        let timestamp = |micros| {
            if micros == 0 {
                0.0
            } else {
                boot_epoch + Duration::from_micros(micros).as_secs_f64()
            }
        };
        Ok(Self {
            main_pid: number("MainPID")?,
            present: fields.get("LoadState") == Some(&"loaded"),
            running: fields.get("ActiveState") == Some(&"active")
                && fields.get("SubState") == Some(&"running"),
            restarts: number("NRestarts")?,
            entered: timestamp(number("ActiveEnterTimestampMonotonic")?),
            exited: timestamp(number("ExecMainExitTimestampMonotonic")?),
            successful: fields.get("Result") == Some(&"success"),
        })
    }

    fn service(&self, healthy: bool) -> Service {
        Service {
            present: self.present,
            running: self.running,
            healthcheck: true,
            healthy,
            restarts: self.restarts,
            started: self.entered,
        }
    }
    fn emit(&self, metrics: &mut Metrics, name: &str, healthy: bool) {
        self.service(healthy)
            .emit(metrics, "homelab-native", name, None);
    }
}

async fn ping(address: SocketAddr) -> Result<bool> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let timeout = Duration::from_secs(3);
    let mut response = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(timeout)
        .build()?
        .get(format!("http://{address}/misc/ping"))
        .send()
        .await?;
    if response.status() != StatusCode::OK {
        return Ok(false);
    }
    let mut size = 0;
    while let Some(chunk) = response.chunk().await? {
        size += chunk.len();
        if size > 1024 {
            return Ok(false);
        }
    }
    Ok(true)
}

/// pgAdmin runs under systemd. Keep its configured project and service labels.
pub(super) async fn pgadmin(address: SocketAddr, now: f64) -> Result<Service> {
    let mut unit = Unit::observe("homelab-pgadmin.service", now - monotonic()?).await?;
    if !unit.present {
        return Ok(Service::default());
    }
    if unit.restarts >= 1_000_000_000 || !(0.0..=now + 300.0).contains(&unit.entered) {
        return Err("invalid_pgadmin_unit_state".into());
    }
    unit.running &= unit.main_pid > 0;
    Ok(unit.service(unit.running && ping(address).await.unwrap_or(false)))
}

fn job(metrics: &mut Metrics, name: &str, ok: bool, timestamp: f64) {
    let labels = &[("task", name)];
    metrics.emit("homelab_storage_job_success", u8::from(ok), labels);
    metrics.emit(
        "homelab_storage_job_last_completion_timestamp_seconds",
        format_args!("{timestamp:.6}"),
        labels,
    );
}

#[cfg(unix)]
pub(crate) fn monotonic() -> Result<f64> {
    let mut ts = std::mem::MaybeUninit::uninit();
    // systemd's *TimestampMonotonic properties use this clock, not CLOCK_BOOTTIME.
    if unsafe { libc::clock_gettime(libc::CLOCK_MONOTONIC, ts.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    let ts = unsafe { ts.assume_init() };
    Ok(ts.tv_sec as f64 + ts.tv_nsec as f64 / 1e9)
}

#[cfg(unix)]
fn storage_mount(path: &Path) -> Result<(bool, bool)> {
    use std::os::{fd::AsRawFd, unix::fs::MetadataExt};
    let parent = path.parent().ok_or("invalid_storage_mount")?;
    let mounted = fs::symlink_metadata(path).is_ok_and(|dir| {
        !dir.is_symlink()
            && fs::metadata(parent)
                .is_ok_and(|above| dir.dev() != above.dev() || dir.ino() == above.ino())
    });
    if !mounted {
        return Ok((false, false));
    }
    let file = fs::File::open(path)?;
    let mut stat = std::mem::MaybeUninit::uninit();
    if unsafe { libc::fstatvfs(file.as_raw_fd(), stat.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    Ok((
        true,
        unsafe { stat.assume_init() }.f_flag & libc::ST_RDONLY == 0,
    ))
}

#[cfg(not(unix))]
pub(crate) fn monotonic() -> Result<f64> {
    Err("app_health_requires_linux".into())
}

#[cfg(not(unix))]
fn storage_mount(_: &Path) -> Result<(bool, bool)> {
    Err("app_health_requires_linux".into())
}

pub(super) async fn nextcloud_status() -> Result<bool> {
    let text = output(
        "/usr/sbin/runuser",
        &[
            "-u",
            "www-data",
            "--",
            "/usr/bin/php",
            "/srv/workspaces/nextcloud/occ",
            "status",
            "--output=json",
        ],
        15,
    )
    .await?;
    Ok(nextcloud_ready(&serde_json::from_str(&text)?) && nextcloud_web().await?)
}

pub(crate) async fn nextcloud_web() -> Result<bool> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut response = Client::builder()
        .no_proxy()
        .redirect(Policy::none())
        .timeout(Duration::from_secs(3))
        .build()?
        .get("http://127.0.0.1/status.php")
        .header(HOST, "nextcloud.home.rajohan.no")
        .send()
        .await?;
    let status = response.status();
    let mut body = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > 8192 - body.len() {
            return Err("nextcloud_status_too_large".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(status == StatusCode::OK && nextcloud_ready(&serde_json::from_slice(&body)?))
}

pub(crate) fn nextcloud_ready(status: &Value) -> bool {
    status["installed"] == true
        && status["maintenance"] == false
        && status["needsDbUpgrade"] == false
}

fn backup_status(directory: &Path, now: f64) -> Result<(bool, f64)> {
    let manifest = directory.join("manifest.json");
    let dump = directory.join("nextcloud.dump");
    if !manifest.symlink_metadata().is_ok_and(|m| m.is_file())
        || !dump
            .symlink_metadata()
            .is_ok_and(|m| m.is_file() && m.len() > 0)
    {
        return Ok((false, 0.0));
    }
    let mut bytes = Vec::new();
    fs::File::open(manifest)?
        .take(65_537)
        .read_to_end(&mut bytes)?;
    if bytes.len() > 65_536 {
        return Err("nextcloud_backup_manifest_too_large".into());
    }
    let manifest: Value = serde_json::from_slice(&bytes)?;
    let stamp = match manifest.get("created") {
        Some(value) => value.as_f64().ok_or("invalid_backup_timestamp")?,
        None => 0.0,
    };
    let ok = manifest["database"] == "nextcloud"
        && manifest["file"] == "nextcloud.dump"
        && manifest["sha256"]
            .as_str()
            .is_some_and(|hash| crate::software::hex(hash, 64))
        && manifest["bytes"].as_u64() == Some(fs::metadata(dump)?.len())
        && stamp > now - 32.0 * 3600.0
        && stamp <= now + 60.0;
    Ok((ok, stamp))
}

pub(super) async fn collect(host: &str, now: f64, metrics: &mut Metrics) -> Result<()> {
    let boot_epoch = now - monotonic()?;
    match host {
        "nas" => {
            let unit = Unit::observe("smbd.service", boot_epoch).await?;
            let (mounted, writable) = storage_mount(Path::new("/srv/storage"))?;
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, 445));
            let listening =
                TcpStream::connect_timeout(&addr, Duration::from_secs(3)).is_ok();
            metrics.emit("homelab_storage_mounted", u8::from(mounted), &[]);
            metrics.emit("homelab_storage_writable_mount", u8::from(writable), &[]);
            unit.emit(metrics, "samba", mounted && writable && listening);
        }
        "nextcloud" => {
            let unit = Unit::observe("php8.4-fpm.service", boot_epoch).await?;
            let healthy = unit.running && nextcloud_status().await.unwrap_or(false);
            let (ok, stamp) = backup_status(Path::new("/var/lib/nextcloud-backup"), now)?;
            job(metrics, "nextcloud-pbs-database", ok, stamp);
            for (name, max_age) in
                [("nextcloud-cron", 900.0), ("nextcloud-shared-scan", 2700.0)]
            {
                let state = Unit::observe(&format!("{name}.service"), boot_epoch).await?;
                job(
                    metrics,
                    name,
                    state.successful && state.exited > now - max_age,
                    state.exited,
                );
            }
            unit.emit(metrics, "nextcloud", healthy);
            let cache = Unit::observe("valkey-server.service", boot_epoch).await?;
            let pong = cache.running
                && output(
                    "/usr/bin/valkey-cli",
                    &["-s", "/run/valkey/valkey.sock", "ping"],
                    3,
                )
                .await
                .is_ok_and(|text| text.trim() == "PONG");
            cache.emit(metrics, "valkey", pong);
        }
        _ => return Err("unknown_native_health_host".into()),
    }
    metrics.emit(
        "homelab_app_inventory_unexpected",
        0,
        &[("project", "homelab-native")],
    );
    Ok(())
}
