use super::{Samples, Value, difference, json, key, label, metrics, state};
use indexmap::IndexSet;

pub(in crate::ops) const HA_MONITOR: &str = "Home Assistant System Monitor";

fn devices<'a>(s: &'a Samples, names: &[&str]) -> IndexSet<(&'a str, &'a str)> {
    names
        .iter()
        .flat_map(|name| s.labels(name))
        .filter_map(|l| label(l, "host").zip(label(l, "device")))
        .collect()
}
pub(in crate::ops) fn filesystems(s: &Samples) -> Vec<Value> {
    let mut rows: Vec<_> = s
        .labels("node_filesystem_size_bytes")
        .filter_map(|l| {
            let (host, device, mount, fs) = (
                label(l, "host")?,
                label(l, "device")?,
                label(l, "mountpoint")?,
                label(l, "fstype")?,
            );
            if ["tmpfs", "devtmpfs", "overlay", "squashfs", "fuse."]
                .iter()
                .any(|p| fs.starts_with(p))
                || matches!(
                    mount.split('/').nth(1),
                    Some("run" | "proc" | "sys" | "dev")
                )
            {
                return None;
            }
            let ls = [
                ("host", host),
                ("device", device),
                ("mountpoint", mount),
                ("fstype", fs),
            ];
            let ok = s.exporter(host, "node")
                && s.measure("node_filesystem_device_error", &ls) != Some(1.0);
            let v = |key: &str| s.measure(key, &ls).filter(|_| ok);
            let size = v("node_filesystem_size_bytes");
            Some(json!({
                "id": key(&[host, device, mount]),
                "host": host,
                "device": device,
                "mount": mount,
                "type": fs,
                "size": size,
                "used": difference(size, v("node_filesystem_free_bytes")),
                "available": v("node_filesystem_avail_bytes"),
                "readOnly": v("node_filesystem_readonly").map(|n| n == 1.0)
            }))
        })
        .collect();
    rows.extend(
        s.labels("homeassistant_sensor_data_size_gib")
            .filter_map(|l| {
                let host = label(l, "host")?;
                let entity = label(l, "entity")?;
                let suffix = entity
                    .strip_prefix("sensor.system_monitor_disk_use_")
                    .filter(|s| !s.is_empty())?;
                if s.labels("node_filesystem_size_bytes")
                    .any(|i| label(i, "host") == Some(host))
                {
                    return None;
                }
                let v = |entity: &str| {
                    let q = [("host", host), ("entity", entity)];
                    s.measure("homeassistant_sensor_data_size_gib", &q)
                        .filter(|_| {
                            s.exporter(host, "homeassistant")
                                && s.measure("homeassistant_entity_available", &q)
                                    == Some(1.0)
                        })
                        .map(|n| n * 1_073_741_824.0)
                };
                let used = v(entity);
                let free = v(&format!("sensor.system_monitor_disk_free_{suffix}"));
                let mount = label(l, "friendly_name")
                    .and_then(|s| s.find(" /").map(|i| &s[i + 1..]))
                    .unwrap_or(suffix);
                Some(json!({
                    "id": key(&[host, entity]),
                    "host": host,
                    "mount": mount,
                    "device": HA_MONITOR,
                    "type": "Reported capacity: used + free",
                    "size": used.zip(free).map(|(u, f)|u+f),
                    "used": used,
                    "available": free,
                    "readOnly": null
                }))
            }),
    );
    rows
}
fn apps(s: &Samples, now: f64) -> Vec<Value> {
    s.rows("homelab_app_expected")
        .filter_map(|(l, n)| {
            let (host, project, service) = (
                label(l, "host")?,
                label(l, "project")?,
                label(l, "service")?,
            );
            if n != Some(1.0) {
                return None;
            }
            let ls = [("host", host), ("project", project), ("service", service)];
            let fresh = s.app_fresh(host, now);
            let v = |n: &str| s.measure(n, &ls).filter(|_| fresh);
            let resource = if s.measure("homelab_native_app_info", &ls) == Some(1.0) {
                "native"
            } else {
                "container"
            };
            let gauge = |name: &str| v(&format!("homelab_{resource}_{name}"));
            let running = v("homelab_app_running");
            let ready = running
                .zip(v("homelab_app_present"))
                .zip(v("homelab_app_ready"))
                .map(|((a, b), c)| a.min(b).min(c));
            let mut row = json!({
                "id": key(&[host, project, service]),
                "host": host,
                "project": project,
                "name": service,
                "resourceSource": resource,
                "state": state(ready, "unhealthy"),
                "restarts": v("homelab_app_restart_count"),
                "startedAt": v("homelab_app_start_timestamp_seconds"),
                "healthcheck": v("homelab_app_healthcheck_present") == Some(1.0)
            });
            let sampled = gauge("last_sample_timestamp_seconds");
            if running == Some(1.0)
                && gauge("metrics_success") == Some(1.0)
                && sampled.is_some_and(|t| metrics::fresh(now, t))
            {
                let limit = gauge("memory_limit_bytes");
                let total = s
                    .measure("node_memory_MemTotal_bytes", &[("host", host)])
                    .filter(|n| *n > 0.0);
                let capacity = limit.and_then(|n| {
                    if n == 0.0 {
                        total
                    } else {
                        Some(total.map_or(n, |t| n.min(t)))
                    }
                });
                let derived = |n: &str| v(&format!("{resource}{n}"));
                row["resources"] = json!({
                    "sampledAt": sampled,
                    "cpuPercent": derived("Cpu"),
                    "memoryUsed": gauge("memory_working_set_bytes"),
                    "memoryLimit": limit,
                    "memoryCapacity": capacity,
                    "pids": gauge("pids"),
                    "networkShared": gauge("network_shared") == Some(1.0),
                    "receive": derived("Receive"),
                    "transmit": derived("Transmit"),
                    "read": derived("Read"),
                    "write": derived("Write")
                });
            }
            Some(row)
        })
        .collect()
}
fn services(s: &Samples) -> Vec<Value> {
    // A failed scrape can remove probe_success entirely. A configured target
    // still has an up series, even on the very first inventory refresh.
    let mut probes = indexmap::IndexMap::new();
    for labels in s.labels("up").chain(s.labels("probe_success")) {
        if label(labels, "job") == Some("probe")
            && let Some(name) = label(labels, "check")
        {
            probes.entry(name).or_insert(labels);
        }
    }
    let mut out: Vec<_> = probes
        .into_iter()
        .map(|(name, labels)| {
            let host = label(labels, "host")
                .or_else(|| label(labels, "component"))
                .unwrap_or("External");
            // All related vectors share the unique configured check label.
            // Samples::measure rejects duplicate, invalid or expired readings.
            let selector = [("job", "probe"), ("check", name)];
            let scrape = match s.measure("up", &selector) {
                Some(1.0) => Some(true),
                Some(0.0) => Some(false),
                _ => None,
            };
            let success = s
                .measure("probe_success", &selector)
                .filter(|value| scrape == Some(true) && matches!(*value, 0.0 | 1.0));
            let reading = |metric| success.and_then(|_| s.measure(metric, &selector));
            let status = reading("probe_http_status_code")
                .filter(|n| n.fract() == 0.0 && (100.0..=599.0).contains(n))
                .map(|n| n as u16);
            let expires = reading("probe_ssl_earliest_cert_expiry")
                .filter(|n| *n >= 1.0 && *n < 253_402_300_800.0)
                .and_then(|n| chrono::DateTime::from_timestamp_secs(n as i64))
                .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Secs, true));
            json!({
                "id": key(&["probe", name]),
                "host":host,
                "name":name,
                "kind":"probe",
                "state":state(success,"unhealthy"),
                "probe": {
                    "scrapeOk":scrape,
                    "durationSeconds":reading("probe_duration_seconds"),
                    "httpStatus":status,
                    "certificateExpiresAt":expires,
                }
            })
        })
        .collect();
    out.extend(s.rows("up").filter_map(|(l, v)| {
        let (host, job) = (label(l, "host")?, label(l, "job")?);
        if job == "probe" {
            return None;
        }
        let hash = crate::ops::sha256(label(l, "instance").unwrap_or("").as_bytes());
        Some(json!({
            "id": key(&["exporter", host, job, &hash[..16]]),
            "host": host,
            "name": job,
            "kind": "exporter",
            "state": state(v, "unhealthy")
        }))
    }));
    out.extend(s.rows("node_systemd_unit_state").filter_map(|(l, v)| {
        let (host, name) = (label(l, "host")?, label(l, "name")?);
        if !name.ends_with(".service") || name.starts_with("user@") {
            return None;
        }
        Some(json!({
            "id": key(&["service", host, name]),
            "host": host,
            "name": name,
            "kind": "service",
            "state": state(v.filter(|_| s.exporter(host, "node")), "stopped")
        }))
    }));
    out
}
pub(in crate::ops) fn pools(s: &Samples) -> Vec<Value> {
    s.labels("pve_storage_info")
        .filter_map(|l| {
            let (host, instance, id, name, node) = (
                label(l, "host")?,
                label(l, "instance")?,
                label(l, "id")?,
                label(l, "storage")?,
                label(l, "node")?,
            );
            let ok = s.exporter(host, "pve");
            let v = |n: &str| {
                s.measure(n, &[("instance", instance), ("id", id)])
                    .filter(|_| ok)
            };
            Some(json!({
                "id": key(&[instance, id]),
                "name": name,
                "node": node,
                "type": label(l, "plugintype").unwrap_or("Unknown"),
                "state": state(v("pve_up"), "unhealthy"),
                "size": v("pve_disk_size_bytes"),
                "used": v("pve_disk_usage_bytes")
            }))
        })
        .collect()
}

pub(super) fn build(s: &Samples, now: f64) -> Value {
    let networks: Vec<_> = devices(
        s,
        &[
            "node_network_up",
            "node_network_speed_bytes",
            "node_network_receive_bytes_total",
            "receive",
        ],
    )
    .into_iter()
    .filter(|(_, d)| *d != "lo")
    .map(|(host, device)| {
        let ok = s.exporter(host, "node");
        let virtual_device = [
            "veth", "tap", "fw", "br", "docker", "vmbr", "virbr", "tun", "wg",
        ]
        .iter()
        .any(|p| device.starts_with(p));
        let value = |n: &str| {
            s.measure(n, &[("host", host), ("device", device)])
                .filter(|_| ok)
        };
        json!({
            "id": key(&[host, device]),
            "host": host,
            "device": device,
            "virtual": virtual_device,
            "up": value("node_network_up").map(|n| n == 1.0),
            "speed": value("node_network_speed_bytes").filter(|n| *n < 1e14),
            "receive": value("receive"),
            "transmit": value("transmit"),
            "errors": value("errors"),
            "drops": value("drops")
        })
    })
    .collect();
    let disks: Vec<_> = devices(s, &["node_disk_read_bytes_total", "read"])
        .into_iter()
        .filter(|(_, d)| !d.starts_with("loop") && !d.starts_with("ram"))
        .map(|(host, device)| {
            let ok = s.exporter(host, "node");
            let v = |n: &str| {
                s.measure(n, &[("host", host), ("device", device)])
                    .filter(|_| ok)
            };
            json!({
                "id": key(&[host, device]),
                "host": host,
                "device": device,
                "read": v("read"),
                "write": v("write"),
                "operations": v("operations"),
                "busyPercent": v("busy")
            })
        })
        .collect();
    let smart: Vec<_> = s
        .rows("smartctl_device_smart_status")
        .filter_map(|(l, n)| {
            let (host, device) = (label(l, "host")?, label(l, "device")?);
            let ok = s.exporter(host, "smartctl");
            let temperature = s
                .measure(
                    "smartctl_device_temperature",
                    &[
                        ("host", host),
                        ("device", device),
                        ("temperature_type", "current"),
                    ],
                )
                .filter(|_| ok);
            let v = |k: &str| {
                s.measure(k, &[("host", host), ("device", device)])
                    .filter(|_| ok)
            };
            Some(json!({
                "id": key(&[host, device]),
                "host": host,
                "device": device,
                "state": state(n.filter(|_| ok), "unhealthy"),
                "temperature": temperature,
                "wearPercent": v("smartctl_device_percentage_used")
            }))
        })
        .collect();
    let power: Vec<_> = s
        .labels("homelab_host_health_collector_success")
        .filter(|l| label(l, "collector") == Some("ups"))
        .filter_map(|l| label(l, "host"))
        .collect::<IndexSet<_>>()
        .into_iter()
        .map(|host| {
            let ok = s.host_health_fresh(host, now);
            let v = |k: &str| {
                s.measure(&format!("homelab_ups_{k}"), &[("host", host)])
                    .filter(|_| ok)
            };
            let flag = |k: &str| match v(k) {
                Some(1.0) => Some(true),
                Some(0.0) => Some(false),
                _ => None,
            };
            let (battery, low, forced) = (
                flag("on_battery"),
                flag("low_battery"),
                flag("forced_shutdown"),
            );
            let state = if [battery, low, forced].contains(&Some(true)) {
                "unhealthy"
            } else if [battery, low, forced] == [Some(false); 3]
                && flag("online") == Some(true)
                && s.host_collector(host, "ups")
            {
                "healthy"
            } else {
                "unknown"
            };
            json!({
                "id": key(&[host, "ups"]),
                "host": host,
                "state": state,
                "onBattery": battery,
                "lowBattery": low,
                "forcedShutdown": forced,
                "charge": v("battery_charge_percent"),
                "runtime": v("battery_runtime_seconds"),
                "load": v("load_percent"),
                "inputVoltage": v("input_voltage_volts"),
                "batteryVoltage": v("battery_voltage_volts"),
                "nominalPower": v("nominal_power_watts"),
                "chargeLow": v("battery_charge_low_percent"),
                "runtimeLow": v("battery_runtime_low_seconds"),
                "transferLow": v("input_transfer_low_volts"),
                "transferHigh": v("input_transfer_high_volts")
            })
        })
        .collect();
    let mut data = json!({});
    data["networks"] = Value::Array(networks);
    data["disks"] = Value::Array(disks);
    data["storage"] = Value::Array(pools(s));
    data["diskHealth"] = Value::Array(smart);
    data["power"] = Value::Array(power);
    data["applications"] = Value::Array(apps(s, now));
    data["services"] = Value::Array(services(s));
    data["filesystems"] = Value::Array(filesystems(s));
    data
}
