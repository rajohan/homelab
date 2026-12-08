use super::{
    http::{Endpoint, failed},
    metrics, object,
};
use crate::Error;
use crate::ops::responses::infrastructure::{
    Point, PowerHistory, ResourceHistory, Series,
};
use chrono::{SecondsFormat, Utc};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::PgPool;

#[derive(Deserialize, Clone, Copy)]
enum Range {
    #[serde(rename = "1h")]
    Hour,
    #[serde(rename = "6h")]
    SixHours,
    #[serde(rename = "24h")]
    Day,
    #[serde(rename = "7d")]
    Week,
}
impl Range {
    fn span(self) -> (&'static str, i64) {
        match self {
            Self::Hour => ("1h", 15),
            Self::SixHours => ("6h", 60),
            Self::Day => ("24h", 300),
            Self::Week => ("7d", 1800),
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostRequest {
    id: String,
    range: Range,
    network: Value,
    disk: Value,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AppRequest {
    id: String,
    range: Range,
}

pub(super) fn schema(op: &str) -> Value {
    let mut fields = json!({"id":{"type":"string","minLength":1,"maxLength":1024},"range":{"enum":["1h","6h","24h","7d"]}});
    if op == "ops_infrastructure_history" {
        fields["network"] = json!({"type":["string","null"],"maxLength":256});
        fields["disk"] = fields["network"].clone();
        object(fields, &["id", "range", "network", "disk"])
    } else {
        object(fields, &["id", "range"])
    }
}

fn device(value: &Value) -> Result<Option<&str>, Error> {
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_str()
        .filter(|s| s.encode_utf16().count() <= 256)
        .map(Some)
        .ok_or_else(|| Error::bad("Invalid device selection."))
}
pub(super) fn check_id(id: &str) -> Result<(), Error> {
    if id.is_empty() || id.encode_utf16().count() > 1024 {
        return Err(Error::bad("Invalid inventory identity."));
    }
    Ok(())
}
pub(super) async fn saved(pool: &PgPool) -> Result<Option<Value>, Error> {
    Ok(sqlx::query_scalar(
        "SELECT value FROM operation_snapshots WHERE key='infrastructure.inventory'",
    )
    .fetch_optional(pool)
    .await?)
}
pub(super) fn find<'a>(inventory: &'a Value, group: &str, id: &str) -> Option<&'a Value> {
    inventory[group]
        .as_array()?
        .iter()
        .find(|row| row["id"] == id)
}
struct Expressions {
    cpu: Option<String>,
    memory: Option<String>,
    capacity: Option<String>,
    receive: Option<String>,
    transmit: Option<String>,
    read: Option<String>,
    write: Option<String>,
    memory_label: &'static str,
}
fn host_expr(inventory: &Value, input: &HostRequest) -> Result<Expressions, Error> {
    let h = find(inventory, "hosts", &input.id)
        .ok_or_else(|| Error::missing("This host is not in the latest inventory."))?;
    let net = device(&input.network)?;
    let disk = device(&input.disk)?;
    for (which, key) in [("networks", net), ("disks", disk)] {
        if let Some(device) = key
            && !inventory[which]
                .as_array()
                .into_iter()
                .flatten()
                .any(|d| d["host"] == h["host"] && d["device"] == device)
        {
            return Err(Error::bad("Select a device from this host's inventory."));
        }
    }
    let host = h["host"].as_str();
    let node = host.is_some()
        && h["guestMetricsConfigured"]
            .as_bool()
            .or_else(|| h["guestMetricsAvailable"].as_bool())
            .unwrap_or(false);
    let selector = format!("host={}", h["host"]);
    let pve = h["pveInstance"]
        .as_str()
        .zip(h["guestId"].as_str())
        .map(|(instance, id)| format!("instance={},id={}", json!(instance), json!(id)));
    let machine = h["kind"] != "node";
    let rate = |node_metric: &str, device: Option<&str>, vm_metric: &str| {
        if host.is_some()
            && let Some(d) = device
        {
            Some(format!(
                "rate({node_metric}{{{selector},device={}}}[5m])",
                json!(d)
            ))
        } else {
            pve.as_ref()
                .filter(|_| machine)
                .map(|p| format!("rate({vm_metric}{{{p}}}[5m])"))
        }
    };
    Ok(Expressions {
        cpu: if node && h["kind"] != "container" {
            Some(format!(
                "100 * (1 - avg(rate(node_cpu_seconds_total{{{selector},mode=\"idle\"}}[5m])))"
            ))
        } else {
            pve.as_ref()
                .map(|p| format!("100 * pve_cpu_usage_ratio{{{p}}}"))
        },
        memory: if node {
            Some(format!(
                "node_memory_MemTotal_bytes{{{selector}}} - node_memory_MemAvailable_bytes{{{selector}}}"
            ))
        } else {
            pve.as_ref()
                .map(|p| format!("pve_memory_usage_bytes{{{p}}}"))
        },
        capacity: if node {
            Some(format!("node_memory_MemTotal_bytes{{{selector}}}"))
        } else {
            pve.as_ref()
                .map(|p| format!("pve_memory_size_bytes{{{p}}}"))
        },
        receive: rate(
            "node_network_receive_bytes_total",
            net,
            "pve_network_receive_bytes_total",
        ),
        transmit: rate(
            "node_network_transmit_bytes_total",
            net,
            "pve_network_transmit_bytes_total",
        ),
        read: rate(
            "node_disk_read_bytes_total",
            disk,
            "pve_disk_read_bytes_total",
        ),
        write: rate(
            "node_disk_written_bytes_total",
            disk,
            "pve_disk_written_bytes_total",
        ),
        memory_label: if node {
            "Used memory"
        } else {
            "Hypervisor memory"
        },
    })
}
pub(super) fn memory_capacity(limit: &str, host_total: &str) -> String {
    let host = format!("(({limit} >= 0) * 0) + on(host) group_left() ({host_total} > 0)");
    format!(
        r#"min by(host,project,service) (label_replace(({limit} > 0), "capacity_source", "limit", "", "") or label_replace(({host}), "capacity_source", "host", "", ""))"#
    )
}
pub(super) fn app_rates(selector: &str, native: bool, historical: bool) -> [String; 5] {
    let (rate, window) = if historical {
        ("rate", "5m")
    } else {
        ("irate", "1m")
    };
    let metric = |name: &str, family: &str| {
        if native {
            let running = format!("homelab_native_unit_running{{{selector}}} == 1");
            let sum = format!(
                "sum by(host,project,service) ({rate}(homelab_native_unit_{name}{{{selector}}}[{window}]) and on(host,project,service,unit) ({running}))"
            );
            if family == "cpu" {
                format!("100 * {sum}")
            } else {
                format!(
                    "{sum} and on(host,project,service) (homelab_native_{family}_available{{{selector}}} == 1)"
                )
            }
        } else {
            let r = format!("{rate}(homelab_container_{name}{{{selector}}}[{window}])");
            if family == "cpu" {
                format!("100 * {r}")
            } else {
                r
            }
        }
    };
    [
        metric("cpu_usage_seconds_total", "cpu"),
        metric("network_rx_bytes_total", "network"),
        metric("network_tx_bytes_total", "network"),
        metric("block_read_bytes_total", "block"),
        metric("block_write_bytes_total", "block"),
    ]
}
fn app_expr(inventory: &Value, id: &str) -> Result<Expressions, Error> {
    let app = find(inventory, "applications", id).ok_or_else(|| {
        Error::missing("This application is not in the latest inventory.")
    })?;
    let (host, project, name) = (
        app["host"].as_str().ok_or_else(failed)?,
        app["project"].as_str().ok_or_else(failed)?,
        app["name"].as_str().ok_or_else(failed)?,
    );
    let selector = format!(
        "host={},project={},service={}",
        json!(host),
        json!(project),
        json!(name)
    );
    let native = app["resourceSource"] == "native";
    let prefix = if native {
        "homelab_native_"
    } else {
        "homelab_container_"
    };
    let age = format!("time() - {prefix}last_sample_timestamp_seconds{{{selector}}}");
    let healthy = format!(
        "({prefix}metrics_success{{{selector}}} == 1) and on(host,project,service) ({age} < 180) and on(host,project,service) ({age} >= -60)"
    );
    let gate = |v: String| Some(format!("{v} and on(host,project,service) ({healthy})"));
    let [cpu, rx, tx, read, write] = app_rates(&selector, native, true);
    Ok(Expressions {
        cpu: gate(cpu),
        memory: gate(format!("{prefix}memory_working_set_bytes{{{selector}}}")),
        capacity: gate(memory_capacity(
            &format!("{prefix}memory_limit_bytes{{{selector}}}"),
            &format!("node_memory_MemTotal_bytes{{host={}}}", json!(host)),
        )),
        receive: gate(rx),
        transmit: gate(tx),
        read: gate(read),
        write: gate(write),
        memory_label: "Working set",
    })
}
async fn series(
    source: &Endpoint,
    range: Range,
    key: &str,
    label: &str,
    expression: Option<String>,
) -> Result<Option<Series>, Error> {
    let Some(expression) = expression else {
        return Ok(None);
    };
    let (duration, step) = range.span();
    let rows = metrics::matrix(
        source,
        &format!("({expression})[{duration}:{step}s]"),
        None,
        750,
    )
    .await?;
    let mut points = Vec::with_capacity(rows.len());
    let mut previous = None;
    for (timestamp, raw) in rows {
        if let Some(prev) = previous
            && timestamp - prev > step as f64 * 1.5
        {
            points.push(Point {
                time: (prev + step as f64) * 1000.0,
                value: None,
            });
        }
        let n = raw
            .parse::<f64>()
            .ok()
            .filter(|x| x.is_finite() && *x >= 0.0);
        points.push(Point {
            time: timestamp * 1000.0,
            value: n,
        });
        previous = Some(timestamp);
    }
    Ok(Some(Series {
        key: key.to_owned(),
        label: label.to_owned(),
        points,
    }))
}
pub(super) async fn read(pool: &PgPool, op: &str, input: Value) -> Result<Value, Error> {
    let source = Endpoint::optional("METRICS")?.ok_or_else(|| {
        Error::precondition("Historical metrics have not been configured.")
    })?;
    let inventory = super::inventory::read(pool).await?.unwrap_or(Value::Null);
    let (expr, range) = if op == "ops_infrastructure_history" {
        let args: HostRequest = serde_json::from_value(input)?;
        check_id(&args.id)?;
        (host_expr(&inventory, &args)?, args.range)
    } else {
        let args: AppRequest = serde_json::from_value(input)?;
        check_id(&args.id)?;
        (app_expr(&inventory, &args.id)?, args.range)
    };
    let (cpu, memory, capacity, rx, tx, read, write) = tokio::try_join!(
        series(&source, range, "cpu", "CPU", expr.cpu),
        series(&source, range, "memory", expr.memory_label, expr.memory),
        series(&source, range, "memoryCapacity", "Capacity", expr.capacity),
        series(&source, range, "receive", "Received", expr.receive),
        series(&source, range, "transmit", "Sent", expr.transmit),
        series(&source, range, "read", "Read", expr.read),
        series(&source, range, "write", "Written", expr.write)
    )?;
    let group =
        |items: Vec<Option<Series>>| items.into_iter().flatten().collect::<Vec<_>>();
    Ok(json!(ResourceHistory {
        captured_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        cpu: group(vec![cpu]),
        memory: group(vec![memory, capacity]),
        network: group(vec![rx, tx]),
        disk: group(vec![read, write])
    }))
}
pub(super) async fn power(pool: &PgPool, input: Value) -> Result<Value, Error> {
    let source = Endpoint::optional("METRICS")?.ok_or_else(|| {
        Error::precondition("Historical metrics have not been configured.")
    })?;
    let inventory = super::inventory::read(pool).await?.unwrap_or(Value::Null);
    let args: AppRequest = serde_json::from_value(input)?;
    check_id(&args.id)?;
    let ups = find(&inventory, "power", &args.id)
        .ok_or_else(|| Error::missing("This UPS is not in the latest inventory."))?;
    // Node exporter keeps serving the collector's last file. A reading counts only while
    // the collector's run was fresh at that sample, so an outage is a gap in the chart.
    let host = &ups["host"];
    let of = |metric: &str| {
        Some(format!(
            "homelab_ups_{metric}{{host={host}}} and on(host) ((time() - homelab_host_health_last_run_timestamp_seconds{{host={host}}}) < 180)"
        ))
    };
    let range = args.range;
    let (charge, runtime, load, input, battery) = tokio::try_join!(
        series(
            &source,
            range,
            "charge",
            "Charge",
            of("battery_charge_percent")
        ),
        series(
            &source,
            range,
            "runtime",
            "Runtime",
            of("battery_runtime_seconds")
        ),
        series(&source, range, "load", "Load", of("load_percent")),
        series(&source, range, "input", "Input", of("input_voltage_volts")),
        series(
            &source,
            range,
            "battery",
            "Battery",
            of("battery_voltage_volts")
        )
    )?;
    let group =
        |items: Vec<Option<Series>>| items.into_iter().flatten().collect::<Vec<_>>();
    Ok(json!(PowerHistory {
        captured_at: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
        charge: group(vec![charge]),
        runtime: group(vec![runtime]),
        load: group(vec![load]),
        voltage: group(vec![input, battery])
    }))
}
