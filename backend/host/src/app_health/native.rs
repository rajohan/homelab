use super::Metrics;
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

const PROPERTIES: &str = "--property=LoadState,ActiveState,SubState,NRestarts,ActiveEnterTimestampMonotonic,Result,ExecMainExitTimestampMonotonic";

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
            present: fields.get("LoadState") == Some(&"loaded"),
            running: fields.get("ActiveState") == Some(&"active")
                && fields.get("SubState") == Some(&"running"),
            restarts: number("NRestarts")?,
            entered: timestamp(number("ActiveEnterTimestampMonotonic")?),
            exited: timestamp(number("ExecMainExitTimestampMonotonic")?),
            successful: fields.get("Result") == Some(&"success"),
        })
    }

    fn emit(&self, metrics: &mut Metrics, service: &str, healthy: bool) {
        let labels = &[("project", "homelab-native"), ("service", service)];
        for (field, value) in [
            ("homelab_app_expected", true),
            ("homelab_app_present", self.present),
            ("homelab_app_running", self.running),
            ("homelab_app_healthcheck_present", true),
            ("homelab_app_healthy", healthy),
            ("homelab_app_ready", self.running && healthy),
        ] {
            metrics.emit(field, u8::from(value), labels);
        }
        metrics.emit("homelab_app_restart_count", self.restarts, labels);
        metrics.emit(
            "homelab_app_start_timestamp_seconds",
            format_args!("{:.6}", self.entered),
            labels,
        );
    }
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

async fn nextcloud_status() -> Result<bool> {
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
    let occ: Value = serde_json::from_str(&text)?;
    // rustls deprecates ring for lacking post-quantum key exchange; it stays until the provider is replaced.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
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
    nextcloud_ready(&occ, status, &body)
}

fn nextcloud_ready(occ: &Value, status: StatusCode, body: &[u8]) -> Result<bool> {
    let web: Value = serde_json::from_slice(body)?;
    let flag = |object: &Value, key: &str| match object.get(key) {
        Some(value) => value.as_bool().ok_or("invalid_nextcloud_status"),
        None => Ok(false),
    };
    Ok(status == StatusCode::OK
        && flag(&web, "installed")?
        && flag(occ, "installed")?
        && !flag(occ, "maintenance")?
        && !flag(occ, "needsDbUpgrade")?)
}

fn backup_status(directory: &Path, now: f64) -> Result<(bool, f64)> {
    let manifest = directory.join("manifest.json");
    let dump = directory.join("nextcloud.dump");
    if !manifest.is_file() || !dump.is_file() {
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
