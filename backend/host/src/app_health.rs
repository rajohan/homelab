mod docker;
mod native;
mod resources;

use crate::Result;
pub(crate) use native::{monotonic, nextcloud_ready, nextcloud_web};
use std::{
    fmt::{Display, Write as _},
    io::Write,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Default)]
struct Metrics(String);

impl Metrics {
    fn emit(&mut self, name: &str, value: impl Display, labels: &[(&str, &str)]) {
        self.0.push_str(name);
        if !labels.is_empty() {
            self.0.push('{');
            for (index, (key, value)) in labels.iter().enumerate() {
                if index > 0 {
                    self.0.push(',');
                }
                self.0.push_str(key);
                self.0.push_str("=\"");
                for c in value.chars() {
                    match c {
                        '\n' => self.0.push_str("\\n"),
                        '"' => self.0.push_str("\\\""),
                        '\\' => self.0.push_str("\\\\"),
                        _ => self.0.push(c),
                    }
                }
                self.0.push('"');
            }
            self.0.push('}');
        }
        writeln!(self.0, " {value}").expect("writing to a String");
    }
}

#[derive(Default)]
struct Service {
    present: bool,
    running: bool,
    healthcheck: bool,
    healthy: bool,
    restarts: u64,
    started: f64,
}

impl Service {
    fn emit(
        &self,
        metrics: &mut Metrics,
        project: &str,
        service: &str,
        namespace_ready: Option<bool>,
    ) {
        let labels = [("project", project), ("service", service)];
        let mut emit =
            |name, value| metrics.emit(name, format_args!("{value:.6}"), &labels);
        let mut ready = self.running && (!self.healthcheck || self.healthy);
        if let Some(attached) = namespace_ready {
            emit("homelab_app_vpn_namespace_ready", f64::from(attached));
            ready &= attached;
        }
        for (name, value) in [
            ("homelab_app_expected", 1.0),
            ("homelab_app_present", f64::from(self.present)),
            ("homelab_app_running", f64::from(self.running)),
            (
                "homelab_app_healthcheck_present",
                f64::from(self.healthcheck),
            ),
            ("homelab_app_healthy", f64::from(self.healthy)),
            ("homelab_app_ready", f64::from(ready)),
            ("homelab_app_restart_count", self.restarts as f64),
            ("homelab_app_start_timestamp_seconds", self.started),
        ] {
            emit(name, value);
        }
    }
}

struct Container {
    project: String,
    row: serde_json::Value,
}

/// `nextcloud-ready`: succeeds only when Nextcloud is installed, answers over HTTP and is
/// neither in maintenance mode nor waiting for a database upgrade. The Nextcloud update
/// target runs it as its health command.
pub(super) async fn ready() -> Result<()> {
    if native::nextcloud_status().await? {
        Ok(())
    } else {
        Err("nextcloud_not_ready".into())
    }
}

pub(super) async fn run(args: &[String]) -> Result<()> {
    #[cfg(unix)]
    if unsafe { libc::geteuid() } != 0 {
        return Err("app_health_requires_root".into());
    }
    let mut stdout = false;
    let mut resources_only = false;
    let mut config = None;
    let mut options = args.iter().map(String::as_str);
    while let Some(arg) = options.next() {
        match arg {
            "--stdout" if !stdout => stdout = true,
            "--resources-only" if !resources_only => resources_only = true,
            "--config" if config.is_none() => {
                config = Some(Path::new(
                    options.next().ok_or("missing_app_health_config")?,
                ))
            }
            _ => return Err("invalid_app_health_option".into()),
        }
    }
    let host = crate::short_hostname()?;
    let host = host.as_str();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
    let mut metrics = Metrics::default();
    let mut containers = Vec::new();
    let result = match host {
        "main" | "edge" | "db" if !resources_only || host != "db" => {
            docker::collect(
                host,
                now,
                &mut metrics,
                resources_only,
                &mut containers,
                config.unwrap_or(Path::new("/etc/homelab/app-health.json")),
            )
            .await
        }
        "nas" | "nextcloud" if !resources_only && config.is_none() => {
            native::collect(host, now, &mut metrics).await
        }
        _ => return Err("unsupported_app_health_host".into()),
    };
    let (success, timestamp, file) = if resources_only {
        resources::collect(&containers, now, &mut metrics).await;
        (
            "homelab_container_collector_success",
            "homelab_container_collector_timestamp_seconds",
            "container-resources.prom",
        )
    } else {
        (
            "homelab_app_collector_success",
            "homelab_app_last_run_timestamp_seconds",
            "app-health.prom",
        )
    };
    metrics.emit(success, u8::from(result.is_ok()), &[]);
    metrics.emit(timestamp, now, &[]);
    if stdout {
        std::io::stdout().lock().write_all(metrics.0.as_bytes())?;
    } else {
        crate::metrics::publish_textfile(
            &Path::new("/var/lib/node_exporter/textfile_collector").join(file),
            &metrics.0,
        )?;
    }
    result
}
