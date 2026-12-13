use super::{Samples, Value, key, label};
use indexmap::IndexMap;
use std::collections::HashSet;

pub(super) fn apply(current: &mut Value, previous: &Value, samples: &Samples, now: f64) {
    if !previous.is_object() {
        return;
    }
    let down = |job: &str, dim: &str| -> HashSet<&str> {
        samples
            .rows("up")
            .filter(|(l, n)| label(l, "job") == Some(job) && *n != Some(1.0))
            .filter_map(|(l, _)| label(l, dim))
            .collect()
    };
    let pve = down("pve", "instance");
    let node = down("node", "host");
    let ha = down("homeassistant", "host");
    let smart = down("smartctl", "host");
    let probes: HashSet<_> = samples
        .rows("up")
        .filter(|(_, v)| *v != Some(1.0))
        .filter_map(|(l, _)| label(l, "check"))
        .collect();
    let monitored: HashSet<_> = samples
        .labels("up")
        .filter(|l| label(l, "job") == Some("node"))
        .filter_map(|l| label(l, "host"))
        .collect();
    for (collection, clear) in [
        ("storage", &["size", "used"][..]),
        ("applications", &["restarts", "startedAt"][..]),
        (
            "filesystems",
            &["size", "used", "available", "readOnly"][..],
        ),
        (
            "networks",
            &["up", "speed", "receive", "transmit", "errors", "drops"][..],
        ),
        ("disks", &["read", "write", "operations", "busyPercent"][..]),
        ("services", &[][..]),
        ("diskHealth", &["temperature", "wearPercent"][..]),
        (
            "power",
            &[
                "onBattery",
                "lowBattery",
                "forcedShutdown",
                "charge",
                "runtime",
                "load",
                "inputVoltage",
                "batteryVoltage",
                "nominalPower",
                "chargeLow",
                "runtimeLow",
                "transferLow",
                "transferHigh",
            ][..],
        ),
    ] {
        let Value::Array(rows) = current[collection].take() else {
            continue;
        };
        let mut out: IndexMap<String, Value> = rows
            .into_iter()
            .filter_map(|r| Some((r["id"].as_str()?.to_owned(), r)))
            .collect();
        for r in previous[collection].as_array().into_iter().flatten() {
            let Some(id) = r["id"].as_str() else {
                continue;
            };
            let host = r["host"].as_str().unwrap_or_default();
            let failed = match collection {
                "storage" => serde_json::from_str::<Vec<String>>(id)
                    .ok()
                    .and_then(|k| k.first().map(|s| pve.contains(s.as_str())))
                    .unwrap_or(false),
                "applications" => {
                    monitored.contains(host) && !samples.app_fresh(host, now)
                }
                "filesystems" => {
                    if id
                        == key(&[
                            host,
                            r["device"].as_str().unwrap_or_default(),
                            r["mount"].as_str().unwrap_or_default(),
                        ])
                    {
                        node.contains(host)
                    } else {
                        ha.contains(host)
                    }
                }
                "services" => {
                    (r["kind"] == "service" && node.contains(host))
                        || (r["kind"] == "probe"
                            && r["name"].as_str().is_some_and(|n| probes.contains(n)))
                }
                "diskHealth" => smart.contains(host),
                // A partial read can still report a critical battery flag.
                "power" => !out.contains_key(id) && !samples.host_health_fresh(host, now),
                _ => node.contains(host),
            };
            if !failed {
                continue;
            }
            let mut kept = r.clone();
            if matches!(
                collection,
                "storage" | "applications" | "services" | "diskHealth" | "power"
            ) {
                kept["state"] = "unknown".into();
            }
            if collection == "applications" {
                kept.as_object_mut().unwrap().remove("resources");
            }
            for &k in clear {
                kept[k] = Value::Null;
            }
            out.insert(id.to_owned(), kept);
        }
        current[collection] = Value::Array(out.into_values().collect());
    }
}
