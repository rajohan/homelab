use super::{Labels, Samples, Value, difference, json, key, label, state};
use std::collections::{HashMap, HashSet};

fn measures(
    samples: &Samples,
    host: Option<&str>,
    pve: Option<(&str, &str)>,
    state: &str,
    pve_reachable: bool,
    now: f64,
) -> Value {
    let guest = host.is_some_and(|h| samples.exporter(h, "node")) && state != "stopped";
    let node = |name: &str| {
        host.filter(|_| guest)
            .and_then(|h| samples.measure(name, &[("host", h)]))
    };
    let capacity = |metric: &str| {
        pve.filter(|_| pve_reachable).and_then(|(instance, id)| {
            samples.measure(metric, &[("instance", instance), ("id", id)])
        })
    };
    let pve_value = |metric: &str| capacity(metric).filter(|_| state == "healthy");
    let total = node("node_memory_MemTotal_bytes");
    let free = node("node_memory_MemAvailable_bytes");
    let swap = node("node_memory_SwapTotal_bytes");
    let pve_used = pve_value("pve_memory_usage_bytes");
    let container = pve.is_some_and(|(_, id)| id.starts_with("lxc/"));
    let guest_used = difference(total, free);
    let cpu = node("cpu")
        .filter(|_| !container)
        .or_else(|| pve_value("pve_cpu_usage_ratio").map(|n| n * 100.0));
    let cores =
        capacity("pve_cpu_usage_limit").or_else(|| node("cores").filter(|_| !container));
    let configured = host.is_some_and(|h| {
        samples
            .labels("up")
            .any(|l| label(l, "host") == Some(h) && label(l, "job") == Some("node"))
    });
    json!({
        "cpuPercent": cpu,
        "cores": cores,
        "memoryUsed": guest_used.or(pve_used),
        "memoryTotal": total.or_else(||pve_value("pve_memory_size_bytes")),
        "allocatedMemory": if pve.is_some(){capacity("pve_memory_size_bytes")}else{total},
        "memorySource": if guest_used.is_some(){"guest"}else if pve_used.is_some(){"hypervisor"}else{"unavailable"},
        "swapUsed": difference(swap, node("node_memory_SwapFree_bytes")),
        "swapTotal": swap,
        "load": [node("node_load1"), node("node_load5"), node("node_load15")],
        "uptime": node("node_boot_time_seconds").map(|t| (now-t).max(0.0)).or_else(||pve_value("pve_uptime_seconds")),
        "provisionedDisk": capacity("pve_disk_size_bytes"),
        "guestMetricsAvailable": guest,
        "guestMetricsConfigured": configured
    })
}
pub(super) fn build(samples: &Samples, previous: &Value, now: f64) -> Vec<Value> {
    let mut inventory: Vec<Labels> = samples
        .labels("pve_node_info")
        .chain(samples.labels("pve_guest_info"))
        .filter(|l| {
            ["id", "instance", "name"]
                .iter()
                .all(|k| label(l, k).is_some())
                && label(l, "template") != Some("1")
        })
        .cloned()
        .collect();
    for h in previous.as_array().into_iter().flatten() {
        let (Some(id), Some(instance), Some(name)) = (
            h["guestId"].as_str(),
            h["pveInstance"].as_str(),
            h["name"].as_str(),
        ) else {
            continue;
        };
        if inventory
            .iter()
            .any(|l| label(l, "id") == Some(id) && label(l, "instance") == Some(instance))
        {
            continue;
        }
        let down = samples.rows("up").find(|(l, v)| {
            label(l, "job") == Some("pve")
                && label(l, "instance") == Some(instance)
                && *v != Some(1.0)
        });
        if let Some((row, _)) = down {
            let mut item: Labels = [
                ("id", id),
                ("instance", instance),
                ("name", name),
                ("host", label(row, "host").unwrap_or("")),
            ]
            .into_iter()
            .map(|(k, v)| (k.into(), v.into()))
            .collect();
            if let Some(node) = h["node"].as_str() {
                item.insert("node".into(), node.into());
            }
            inventory.push(item);
        }
    }
    let mut counts = HashMap::new();
    for item in &inventory {
        *counts.entry(item["name"].as_str()).or_insert(0usize) += 1;
    }
    let mut linked = HashSet::new();
    let mut out = Vec::new();
    for item in &inventory {
        let (name, instance, id) = (
            &item["name"],
            item["instance"].as_str(),
            item["id"].as_str(),
        );
        let host = (counts[name.as_str()] == 1).then_some(name.as_str());
        if let Some(h) = host {
            linked.insert(h);
        }
        let reachable = label(item, "host").is_some_and(|s| samples.exporter(s, "pve"));
        let status = state(
            samples
                .measure("pve_up", &[("instance", instance), ("id", id)])
                .filter(|_| reachable),
            "stopped",
        );
        let mut row =
            measures(samples, host, Some((instance, id)), status, reachable, now);
        row["id"] = key(&["pve", instance, id]).into();
        row["name"] = json!(name);
        row["kind"] = if id.starts_with("node/") {
            "node"
        } else if id.starts_with("lxc/") {
            "container"
        } else {
            "vm"
        }
        .into();
        row["node"] = json!(label(item, "node"));
        row["guestId"] = id.into();
        row["host"] = json!(host);
        row["pveInstance"] = instance.into();
        row["state"] = status.into();
        out.push(row);
    }
    for l in samples.labels("up") {
        let Some(h) = label(l, "host") else {
            continue;
        };
        if label(l, "job") != Some("node") || !linked.insert(h) {
            continue;
        }
        let status = if samples.exporter(h, "node") {
            "healthy"
        } else {
            "unknown"
        };
        let mut row = measures(samples, Some(h), None, status, false, now);
        row["id"] = key(&["node", h]).into();
        row["name"] = h.into();
        row["kind"] = "host".into();
        row["node"] = Value::Null;
        row["guestId"] = Value::Null;
        row["host"] = h.into();
        row["pveInstance"] = Value::Null;
        row["state"] = status.into();
        out.push(row);
    }
    out.sort_by_cached_key(|h| h["name"].as_str().unwrap_or_default().to_lowercase());
    out
}
