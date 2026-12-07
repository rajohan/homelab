//! Bounded, read-only self-test, ZFS and kernel storage error collection.
//!
//! The smartctl exporter owns the normal SMART metrics. This adds only the age of the
//! last self-tests and the ZFS scan and error details. No test or repair is started.

use crate::{
    Result,
    monitoring::{self, Output},
};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::Value;
use std::{fmt, path::Path, time::Duration};

const CONFIG: &str = "/etc/homelab-monitoring/disk-health.json";
const TEXTFILE: &str = "/var/lib/node_exporter/textfile_collector/storage-detail.prom";
const KERNEL_ROWS: usize = 2001;
const ERROR: &str = "(?i)(?:I/O error|Buffer I/O|blk_update_request.*error|critical medium error|EXT4-fs (?:error|warning)|XFS.*(?:Corruption|corruption|metadata I/O error)|mmc[0-9].*(?:timeout|timed out|error)|nvme.*(?:I/O.*timeout|reset controller|Device not ready))";

/// JSON with the objects in document order: the pools and their devices are written in
/// the order `zpool` lists them.
enum Tree {
    Leaf(Value),
    Object(Vec<(String, Tree)>),
}

impl Tree {
    fn get(&self, key: &str) -> Option<&Tree> {
        match self {
            Tree::Object(fields) => fields
                .iter()
                .rev()
                .find(|field| field.0 == key)
                .map(|field| &field.1),
            Tree::Leaf(_) => None,
        }
    }
    fn text(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(Tree::Leaf(Value::String(text))) => Some(text),
            _ => None,
        }
    }
    fn fields(&self) -> Result<&[(String, Tree)]> {
        match self {
            Tree::Object(fields) => Ok(fields),
            Tree::Leaf(_) => Err("unexpected_pool_data".into()),
        }
    }
    /// A count that is absent is zero where `absent` allows it.
    fn count(&self, key: &str, absent: bool) -> Result<f64> {
        match self.get(key) {
            Some(Tree::Leaf(value)) => number(value),
            None if absent => Ok(0.0),
            _ => Err("invalid_native_number".into()),
        }
    }
}

impl<'de> Deserialize<'de> for Tree {
    fn deserialize<D: Deserializer<'de>>(
        source: D,
    ) -> std::result::Result<Self, D::Error> {
        struct Ordered;
        impl<'de> Visitor<'de> for Ordered {
            type Value = Tree;
            fn expecting(&self, out: &mut fmt::Formatter) -> fmt::Result {
                out.write_str("JSON")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut map: A,
            ) -> std::result::Result<Tree, A::Error> {
                let mut fields = Vec::new();
                while let Some(field) = map.next_entry()? {
                    fields.push(field);
                }
                Ok(Tree::Object(fields))
            }
            fn visit_bool<E>(self, value: bool) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(value.into()))
            }
            fn visit_i64<E>(self, value: i64) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(value.into()))
            }
            fn visit_u64<E>(self, value: u64) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(value.into()))
            }
            fn visit_f64<E>(self, value: f64) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(value.into()))
            }
            fn visit_str<E>(self, value: &str) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(value.into()))
            }
            fn visit_unit<E>(self) -> std::result::Result<Tree, E> {
                Ok(Tree::Leaf(Value::Null))
            }
            fn visit_seq<A: serde::de::SeqAccess<'de>>(
                self,
                mut items: A,
            ) -> std::result::Result<Tree, A::Error> {
                let mut values = Vec::new();
                while let Some(value) = items.next_element::<Value>()? {
                    values.push(value);
                }
                Ok(Tree::Leaf(values.into()))
            }
        }
        source.deserialize_any(Ordered)
    }
}

fn number(value: &Value) -> Result<f64> {
    value
        .as_f64()
        .filter(|number| number.is_finite() && *number >= 0.0)
        .ok_or_else(|| "invalid_native_number".into())
}

/// Whole numbers stay whole, and every other value is written like a Python float.
fn plain(value: &Value) -> Result<String> {
    match (value.as_i64(), value.as_u64(), value.as_f64()) {
        (Some(whole), _, _) => Ok(whole.to_string()),
        (_, Some(whole), _) => Ok(whole.to_string()),
        (_, _, Some(float)) => Ok(format!("{float:?}")),
        _ => Err("invalid_native_number".into()),
    }
}

async fn run(args: &[&str], smart: bool) -> Result<String> {
    let (status, text) = monitoring::read_only(args, Duration::from_secs(8)).await?;
    // The low three bits of smartctl mean that the device could not be read.
    let failed = match status.code() {
        Some(code) if smart => code & 7 != 0,
        Some(code) => code != 0,
        None => true,
    };
    if failed {
        return Err("native_read_failed".into());
    }
    Ok(text)
}

struct Lines(Vec<String>);
impl Lines {
    fn metric(&mut self, name: &str, value: impl fmt::Display, labels: &[(&str, &str)]) {
        let labels = labels
            .iter()
            .map(|(key, text)| format!("{key}={}", Value::from(*text)))
            .collect::<Vec<_>>()
            .join(",");
        self.0.push(if labels.is_empty() {
            format!("{name} {value}")
        } else {
            format!("{name}{{{labels}}} {value}")
        });
    }
}

struct Test {
    seen: bool,
    age: Option<f64>,
    latest: String,
}

fn test_metrics(data: &Value) -> Result<[(&'static str, Test); 2]> {
    let missing = || "unexpected_test_log";
    let hours = number(&data["power_on_time"]["hours"])?;
    let ata = match data["device"]["protocol"].as_str() {
        Some("ATA") => true,
        Some("NVMe") => false,
        _ => return Err("unsupported_test_log_protocol".into()),
    };
    let log = if ata {
        &data["ata_smart_self_test_log"]["standard"]
    } else {
        &data["nvme_self_test_log"]
    };
    let table = match log.as_object().ok_or_else(missing)?.get("table") {
        Some(table) => table.as_array().ok_or_else(missing)?.as_slice(),
        None => &[],
    };
    // Code, result and the power-on hours at which the test ran.
    let mut tests = Vec::new();
    for row in table {
        let present = |value: &Value| (!value.is_null()).then(|| value.clone());
        let (code, result, at) = if ata {
            let status = row["status"]["value"].as_i64().ok_or_else(missing)?;
            (
                &row["type"]["value"],
                Value::from(status >> 4),
                &row["lifetime_hours"],
            )
        } else {
            (
                &row["self_test_code"]["value"],
                present(&row["self_test_result"]["value"]).ok_or_else(missing)?,
                &row["power_on_hours"],
            )
        };
        if code.is_null() || at.is_null() {
            return Err(missing().into());
        }
        tests.push((code.as_f64(), result, at));
    }
    let kind = |code: f64, name: &'static str| -> Result<(&'static str, Test)> {
        let relevant = tests
            .iter()
            .filter(|test| test.0 == Some(code))
            .collect::<Vec<_>>();
        let mut successful = relevant
            .iter()
            .filter(|test| test.1.as_f64() == Some(0.0))
            .map(|test| number(test.2));
        // The native tables are newest first. ATA log hours are 16 bits wide, while
        // NVMe hours must not wrap at that boundary.
        let age = match successful.next().transpose()? {
            Some(at) if ata => Some((hours - at).rem_euclid(65536.0)),
            Some(at) => Some(number(&Value::from(hours - at))?),
            None => None,
        };
        successful.try_for_each(|at| at.map(|_| ()))?;
        let latest = match relevant.first() {
            Some(test) => plain(&test.1)?,
            None => "-1".into(),
        };
        Ok((
            name,
            Test {
                seen: age.is_some(),
                age,
                latest,
            },
        ))
    };
    Ok([kind(1.0, "short")?, kind(2.0, "long")?])
}

async fn device(
    lines: &mut Lines,
    device: &Value,
    label: &str,
    path: &str,
) -> Result<()> {
    let data = serde_json::from_str(&run(&["smartctl", "-a", "-j", path], true).await?)?;
    let tests = test_metrics(&data)?;
    let deadline = number(&device["initial_long_deadline"])?;
    let name = [("device", label)];
    lines.metric("homelab_disk_native_read_success", 1, &name);
    lines.metric(
        "homelab_disk_native_read_timestamp_seconds",
        monitoring::unix_time()? as u64,
        &name,
    );
    for (kind, test) in tests {
        let labels = [("device", label), ("test_type", kind)];
        lines.metric(
            "homelab_disk_test_success_seen",
            u8::from(test.seen),
            &labels,
        );
        if let Some(age) = test.age {
            lines.metric(
                "homelab_disk_test_success_age_hours",
                format!("{age:?}"),
                &labels,
            );
        }
        lines.metric("homelab_disk_test_latest_result", test.latest, &labels);
    }
    lines.metric(
        "homelab_disk_initial_long_test_deadline_seconds",
        format!("{deadline:?}"),
        &name,
    );
    Ok(())
}

fn vdevs(lines: &mut Lines, pool: &str, tree: Option<&Tree>) -> Result<()> {
    let Some(tree) = tree else { return Ok(()) };
    for (_, vdev) in tree.fields()? {
        if vdev.text("vdev_type") == Some("disk") {
            for kind in ["read", "write", "checksum"] {
                let errors = vdev.count(&format!("{kind}_errors"), false)?;
                let path = vdev.text("path").ok_or("unexpected_pool_data")?;
                let device = Path::new(path)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("");
                lines.metric(
                    "homelab_zfs_device_errors",
                    format!("{errors:?}"),
                    &[("pool", pool), ("device", device), ("error_type", kind)],
                );
            }
        }
        vdevs(lines, pool, vdev.get("vdevs"))?;
    }
    Ok(())
}

async fn zfs(lines: &mut Lines, expected: &[Value]) -> Result<()> {
    let text = run(&["zpool", "status", "-j", "--json-int"], false).await?;
    let status: Tree = serde_json::from_str(&text)?;
    let pools = status
        .get("pools")
        .ok_or("unexpected_pool_data")?
        .fields()?;
    let mut found = pools.iter().map(|pool| pool.0.as_str()).collect::<Vec<_>>();
    let mut wanted = expected
        .iter()
        .map(|name| name.as_str().ok_or("unexpected_pool_inventory"))
        .collect::<std::result::Result<Vec<_>, _>>()?;
    for names in [&mut found, &mut wanted] {
        names.sort_unstable();
        names.dedup();
    }
    if found != wanted {
        return Err("unexpected_pool_inventory".into());
    }
    let empty = Tree::Object(Vec::new());
    for (name, pool) in pools {
        pool.fields()?;
        let scan = pool.get("scan_stats").unwrap_or(&empty);
        scan.fields()?;
        let finished = scan.text("function") == Some("SCRUB")
            && scan.text("state") == Some("FINISHED");
        let label = [("pool", name.as_str())];
        lines.metric("homelab_zfs_scrub_completed", u8::from(finished), &label);
        lines.metric(
            "homelab_zfs_scan_running",
            u8::from(scan.text("state") == Some("SCANNING")),
            &label,
        );
        let ended = if finished {
            format!("{:?}", scan.count("end_time", true)?)
        } else {
            "0".into()
        };
        lines.metric("homelab_zfs_scrub_end_timestamp_seconds", ended, &label);
        lines.metric(
            "homelab_zfs_scan_errors",
            format!("{:?}", scan.count("errors", true)?),
            &label,
        );
        lines.metric(
            "homelab_zfs_data_errors",
            format!("{:?}", pool.count("error_count", false)?),
            &label,
        );
        vdevs(
            lines,
            name,
            Some(pool.get("vdevs").ok_or("unexpected_pool_data")?),
        )?;
    }
    Ok(())
}

async fn kernel(lines: &mut Lines) -> Result<()> {
    let raw = run(
        &[
            "journalctl",
            "-k",
            "--since",
            "-30 minutes",
            "-n",
            "2001",
            "-o",
            "json",
            "--no-pager",
            "--output-fields=MESSAGE",
        ],
        false,
    )
    .await?;
    let pattern = regex::Regex::new(ERROR)?;
    let rows = raw
        .lines()
        .map(serde_json::from_str::<serde_json::Map<String, Value>>)
        .collect::<std::result::Result<Vec<_>, _>>()?;
    let errors = rows
        .iter()
        .filter(|row| {
            row.get("MESSAGE")
                .and_then(Value::as_str)
                .is_some_and(|message| pattern.is_match(message))
        })
        .count();
    lines.metric("homelab_storage_kernel_errors_recent", errors, &[]);
    // A full window means that older errors may have been cut off.
    lines.metric(
        "homelab_storage_detail_read_success",
        u8::from(rows.len() < KERNEL_ROWS),
        &[("collector", "kernel")],
    );
    Ok(())
}

async fn collect(config: &Value) -> Result<String> {
    let mut lines = Lines(Vec::new());
    let devices = match config.get("devices") {
        Some(devices) => devices
            .as_array()
            .ok_or("invalid_disk_inventory")?
            .as_slice(),
        None => &[],
    };
    for entry in devices {
        let (Some(label), Some(path)) = (entry["label"].as_str(), entry["path"].as_str())
        else {
            return Err("invalid_disk_inventory".into());
        };
        let before = lines.0.len();
        if device(&mut lines, entry, label, path).await.is_err() {
            lines.0.truncate(before);
            lines.metric("homelab_disk_native_read_success", 0, &[("device", label)]);
        }
    }
    if let Some(pools) = config.get("zfs").and_then(Value::as_array)
        && !pools.is_empty()
    {
        let success = zfs(&mut lines, pools).await.is_ok();
        lines.metric(
            "homelab_storage_detail_read_success",
            u8::from(success),
            &[("collector", "zfs")],
        );
    }
    if kernel(&mut lines).await.is_err() {
        lines.metric(
            "homelab_storage_detail_read_success",
            0,
            &[("collector", "kernel")],
        );
    }
    lines.metric(
        "homelab_storage_detail_last_run_timestamp_seconds",
        monitoring::unix_time()? as u64,
        &[],
    );
    Ok(lines.0.join("\n") + "\n")
}

pub(super) async fn run_verb(options: &[String]) -> Result<()> {
    let stdout = match options {
        [] => false,
        [option] if option == "--stdout" => true,
        _ => return Err("invalid_storage_detail_option".into()),
    };
    let config: Value = serde_json::from_slice(&std::fs::read(CONFIG)?)?;
    if config["host"].as_str() != Some(&monitoring::short_hostname()?) {
        return Err("disk_inventory_for_another_host".into());
    }
    let output = collect(&config).await?;
    if stdout {
        print!("{output}");
        return Ok(());
    }
    monitoring::publish(
        Path::new(TEXTFILE),
        output.as_bytes(),
        &Output {
            prefix: ".storage-detail-",
            mode: 0o644,
            root_directory: false,
            forbidden: 0,
        },
    )
}
