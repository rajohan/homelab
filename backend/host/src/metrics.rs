mod cgroup;
mod unit_health;
pub(crate) use cgroup::cpus;

use crate::{Result, command, files};
use serde::Deserialize;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::{Display, Write as _},
    fs::{self, File},
    io::{Read, Write},
    path::Path,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const ROOT: &str = "/sys/fs/cgroup";
const ONLINE: &str = "/sys/devices/system/cpu/online";
const TARGET: &str = "/var/lib/homelab-native-resources/native-resources.prom";
const PROPERTIES: &str = "--property=Id,LoadState,ActiveState,SubState,NRestarts,ActiveEnterTimestampMonotonic,ControlGroup,IPAccounting,IPIngressBytes,IPEgressBytes,IOAccounting,IOReadBytes,IOWriteBytes";
type Fields<'a> = BTreeMap<&'a str, &'a str>;
#[derive(Deserialize)]
struct App {
    project: String,
    service: String,
    units: BTreeMap<String, bool>,
}

fn read(p: &Path) -> Result<String> {
    let mut out = String::new();
    File::open(p)?.take(65537).read_to_string(&mut out)?;
    if out.len() > 65536 {
        return Err("oversized_metric_source".into());
    }
    out.truncate(out.trim_end().len());
    Ok(out)
}
fn inventory(config: &Path, host: &str) -> Result<(Vec<App>, BTreeSet<String>)> {
    let mut configured: BTreeMap<String, Vec<App>> =
        serde_json::from_str(&read(config)?)?;
    let apps = configured
        .remove(host)
        .ok_or("missing_resource_inventory")?;
    if apps.is_empty() || apps.len() > 16 {
        return Err("invalid_resource_inventory".into());
    }
    let mut ids = BTreeSet::new();
    let mut units = BTreeSet::new();
    for app in &apps {
        if [&app.project, &app.service].iter().any(|s| {
            s.is_empty()
                || s.len() > 80
                || !s
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
        }) || !ids.insert((&app.project, &app.service))
            || app.units.len() > 16
            || !app.units.values().any(|required| *required)
        {
            return Err("invalid_metric_identity".into());
        }
        for name in app.units.keys() {
            let base = name.strip_suffix(".service").ok_or("invalid_metric_unit")?;
            if base.is_empty()
                || base.len() > 120
                || !base
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"_.@-".contains(&b))
                || !units.insert(name.clone())
            {
                return Err("invalid_metric_unit".into());
            }
        }
    }
    if units.len() > 32 {
        return Err("too_many_resource_units".into());
    }
    Ok((apps, units))
}
fn sample(
    app: &App,
    states: &BTreeMap<&str, Fields>,
    online: &BTreeSet<u16>,
    now: f64,
    labels: &str,
) -> Result<String> {
    let mut rows = String::new();
    let mut running = Vec::new();
    for (name, required) in &app.units {
        let fields = states.get(name.as_str()).ok_or("unobserved_service")?;
        let active = matches!(fields.get("ActiveState"), Some(&"active" | &"activating"))
            && fields.get("ControlGroup").is_some_and(|v| !v.is_empty());
        if fields.get("LoadState") != Some(&"loaded") || *required && !active {
            return Err("unobserved_service".into());
        }
        let tags = format!("{labels},unit=\"{name}\"");
        metric(&mut rows, "unit_running", &tags, u8::from(active))?;
        if !active {
            continue;
        }
        let unit = cgroup::Unit::read(Path::new(ROOT), fields)?;
        metric(
            &mut rows,
            "unit_cpu_usage_seconds_total",
            &tags,
            unit.seconds,
        )?;
        for (key, value) in [
            ("unit_network_rx_bytes_total", unit.network[0]),
            ("unit_network_tx_bytes_total", unit.network[1]),
            ("unit_block_read_bytes_total", unit.disk[0]),
            ("unit_block_write_bytes_total", unit.disk[1]),
        ] {
            if let Some(v) = value {
                metric(&mut rows, key, &tags, v)?
            }
        }
        running.push(unit);
    }
    let bound = cgroup::limits(Path::new(ROOT), &running, online)?;
    metric(&mut rows, "cpu_capacity_cores", labels, bound.cores)?;
    if let Some(memory) = running.iter().map(|u| u.memory).sum::<Option<u128>>() {
        metric(
            &mut rows,
            "memory_limit_bytes",
            labels,
            bound.memory.unwrap_or(0),
        )?;
        metric(&mut rows, "memory_working_set_bytes", labels, memory)?;
    }
    metric(
        &mut rows,
        "pids",
        labels,
        running.iter().map(|u| u.pids).sum::<u128>(),
    )?;
    metric(&mut rows, "last_sample_timestamp_seconds", labels, now)?;
    metric(
        &mut rows,
        "network_available",
        labels,
        u8::from(
            running
                .iter()
                .all(|u| u.network.iter().all(Option::is_some)),
        ),
    )?;
    metric(
        &mut rows,
        "block_available",
        labels,
        u8::from(running.iter().all(|u| u.disk.iter().all(Option::is_some))),
    )?;
    Ok(rows)
}
fn metric(out: &mut String, key: &str, tags: &str, value: impl Display) -> Result<()> {
    writeln!(out, "homelab_native_{key}{{{tags}}} {value}")?;
    Ok(())
}
pub(crate) fn publish_textfile(path: &Path, text: &str) -> Result<()> {
    let parent = path.parent().ok_or("missing_metric_directory")?;
    if parent.canonicalize()? != parent {
        return Err("unexpected_metric_directory".into());
    }
    match fs::symlink_metadata(path) {
        Ok(m) if !m.is_file() => return Err("unexpected_metric_target".into()),
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
        _ => (),
    }
    let mut tmp = tempfile::Builder::new()
        .prefix(".homelab-metrics-")
        .tempfile_in(parent)?;
    tmp.write_all(text.as_bytes())?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tmp.as_file()
            .set_permissions(fs::Permissions::from_mode(0o644))?;
    }
    tmp.persist(path)?;
    Ok(())
}
pub(super) async fn collect(args: &[String]) -> Result<()> {
    let mut args = args.iter().map(String::as_str);
    let mut config = "/etc/homelab-native-resources.json";
    let mut stdout = false;
    let unit_health = std::env::var("HOMELAB_NATIVE_UNIT_HEALTH").as_deref() == Ok("1");
    while let Some(arg) = args.next() {
        match arg {
            "--stdout" => stdout = true,
            "--config" => config = args.next().ok_or("missing_resource_inventory")?,
            _ => return Err("invalid_metric_option".into()),
        }
    }
    let host = read(Path::new("/proc/sys/kernel/hostname"))?;
    let (apps, units) =
        inventory(Path::new(config), host.split('.').next().unwrap_or(""))?;
    let args = std::iter::once("show")
        .chain(units.iter().map(String::as_str))
        .chain([PROPERTIES]);
    let response = command::capture_with_timeout(
        "/usr/bin/systemctl",
        args,
        false,
        Duration::from_secs(3),
    )
    .await
    .ok()
    .filter(|(s, b)| (s.success() || s.code() == Some(4)) && b.len() <= 131072)
    .map(|(_, b)| b)
    .unwrap_or_default();
    let mut states = BTreeMap::new();
    for block in response.trim_end().split("\n\n") {
        let fields: Fields = block.lines().filter_map(|l| l.split_once('=')).collect();
        if let Some(&name) = fields.get("Id")
            && units.contains(name)
        {
            states.insert(name, fields);
        }
    }
    let online = read(Path::new(ONLINE)).and_then(|s| cgroup::cpus(&s)).ok();
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs_f64();
    let boot_epoch = if unit_health {
        Some(now - crate::app_health::monotonic()?)
    } else {
        None
    };
    let mut text = String::new();
    if unit_health {
        writeln!(text, "homelab_app_last_run_timestamp_seconds {now}")?;
        writeln!(
            text,
            "homelab_app_collector_success {}",
            u8::from(!states.is_empty())
        )?;
    }
    for app in &apps {
        let labels = format!("project=\"{}\",service=\"{}\"", app.project, app.service);
        if let Some(boot) = boot_epoch {
            unit_health::write(&mut text, app, &states, &labels, boot)?;
        }
        metric(&mut text, "app_info", &labels, 1)?;
        let rows = online
            .as_ref()
            .and_then(|online| sample(app, &states, online, now, &labels).ok());
        if let Some(r) = &rows {
            text.push_str(r)
        }
        metric(
            &mut text,
            "metrics_success",
            &labels,
            u8::from(rows.is_some()),
        )?;
    }
    if stdout {
        std::io::stdout().lock().write_all(text.as_bytes())?;
        Ok(())
    } else {
        let path = Path::new(TARGET);
        files::directory(path.parent().ok_or("missing_metric_directory")?, false)?;
        publish_textfile(path, &text)
    }
}
